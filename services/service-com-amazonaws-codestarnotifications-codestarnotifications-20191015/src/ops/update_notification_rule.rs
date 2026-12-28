// SPDX-License-Identifier: CC0-1.0

//! @op UpdateNotificationRule
//!
//! Mutates only the members the request supplies on the stored rule (an absent member
//! leaves the stored value alone, a supplied list REPLACES the stored one), bumps
//! `LastModifiedTimestamp`, and answers with an empty body. Replacing `Targets`
//! unsubscribes the rule from the addresses it no longer carries and registers the ones
//! it gains.
//!
//! ---
//!
//! # Modeled contract for `UpdateNotificationRule`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-codestarnotifications-codestarnotifications-20191015/smithy-model/com-amazonaws-codestarnotifications-codestarnotifications-20191015.json")
//! ```
//!
//! Updates a notification rule for a resource. You can change the events that trigger the
//! notification rule, the status of the rule, and the targets that receive the
//! notifications. To add or remove tags for a notification rule, you must use TagResource
//! and UntagResource.
//!
//! ## Input
//!
//! * `Arn` (NotificationRuleArn, pattern
//!   ^arn:aws[^:\s]*:codestar-notifications:[^:\s]+:\d{12}:notificationrule\/(.*\S)?$)
//!   **required** — The Amazon Resource Name (ARN) of the notification rule.
//! * `DetailType` (DetailType, one of: BASIC | FULL) — The level of detail to include in the
//!   notifications for this resource. BASIC will include only the contents of the event as it
//!   would appear in Amazon CloudWatch. FULL will include any supplemental information
//!   provided by CodeStar Notifications and/or the service for the resource for which the
//!   notification is created.
//! * `EventTypeIds` (EventTypeIds) — A list of event types associated with this notification
//!   rule. For a complete list of event types and IDs, see Notification concepts in the
//!   Developer Tools Console User Guide.
//! * `Name` (NotificationRuleName, len 1..64, pattern ^[A-Za-z0-9\-_ ]+$) — The name of the
//!   notification rule.
//! * `Status` (NotificationRuleStatus, one of: DISABLED | ENABLED) — The status of the
//!   notification rule. Valid statuses include enabled (sending notifications) or disabled
//!   (not sending notifications).
//! * `Targets` (Targets, len 0..10) — The address and type of the targets to receive
//!   notifications from this notification rule.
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
// `UpdateNotificationRuleError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-codestarnotifications-codestarnotifications-20191015.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `UpdateNotificationRuleError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
// `extra_errors` widens the accepted set with a shape the SERVICE models but this operation
// does not list: `AccessDeniedException` (HTTP 403), which is what a request naming a
// resource no policy for these actions can grant is refused with, before anything is
// validated or looked up (`crate::state::rule_arn`).
#[smithy_macros::operation_error(
    "com.amazonaws.codestarnotifications#UpdateNotificationRule",
    extra_errors = ["AccessDeniedException"]
)]
#[derive(Debug)]
pub enum UpdateNotificationRuleErrorModeled {
    AccessDeniedException(AccessDeniedException),
    ConfigurationException(ConfigurationException),
    ResourceNotFoundException(ResourceNotFoundException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::update_notification_rule::UpdateNotificationRuleError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type UpdateNotificationRuleError = crate::scaffolded::Scaffolded<UpdateNotificationRuleErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<UpdateNotificationRuleErrorModeled> for UpdateNotificationRuleError {
    fn from(modeled: UpdateNotificationRuleErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// HTTP 400 `ValidationException`: "One or more parameter values are not valid."
fn invalid(message: impl Into<String>) -> UpdateNotificationRuleError {
    UpdateNotificationRuleErrorModeled::ValidationException(ValidationException {
        message: Some(message.into()),
    })
    .into()
}

/// HTTP 403 `AccessDeniedException`: the caller may not act on the resource the request
/// named.
fn access_denied(message: impl Into<String>) -> UpdateNotificationRuleError {
    UpdateNotificationRuleErrorModeled::AccessDeniedException(AccessDeniedException {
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
fn refused_arn(refusal: crate::state::RuleArnRefusal) -> UpdateNotificationRuleError {
    refusal.into_error(access_denied, invalid)
}

/// HTTP 400 `ConfigurationException`: "Some or all of the configuration is incomplete,
/// missing, or not valid."
fn misconfigured(message: impl Into<String>) -> UpdateNotificationRuleError {
    UpdateNotificationRuleErrorModeled::ConfigurationException(ConfigurationException {
        message: Some(message.into()),
    })
    .into()
}

/// The `UpdateNotificationRule` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct UpdateNotificationRule<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> UpdateNotificationRule<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for UpdateNotificationRule<Eng>
{
    type Input = UpdateNotificationRuleInput;
    type Output = UpdateNotificationRuleOutput;
    type Error = UpdateNotificationRuleError;

    const NAME: &'static str = "UpdateNotificationRule";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::UPDATE_NOTIFICATION_RULE_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::UPDATE_NOTIFICATION_RULE_OUTPUT_SCHEMA;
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

        if let Some(event_type_ids) = input.event_type_ids.as_deref() {
            // The same catalog the create path resolves against: a rule cannot be
            // re-pointed at an event the service does not publish either.
            if let Some(reason) = st::event_type_ids_violation(event_type_ids) {
                return Err(invalid(reason));
            }
        }
        // `DetailType` and `Status` carry no check here: each targets a modelled enum, so
        // a value outside its value set is refused by the framework's constraint walk
        // before this handler runs, worded by `crate::service::validation` — the one
        // wording this service states a modelled constraint with. What this handler
        // applies is only what the MODEL cannot express.
        let new_targets = match input.targets.as_deref() {
            Some(targets) => {
                // The same restriction the create path applies to a target type: a rule
                // cannot be re-wired to a target type the service does not publish
                // either.
                if let Some(reason) = st::target_types_violation(targets) {
                    return Err(invalid(reason));
                }
                Some(st::rule_targets_from(targets).map_err(misconfigured)?)
            }
            None => None,
        };

        let Some(state) = st::service_state(&*self.engine) else {
            // This service's store is the shared `InMemoryEngine`. Mounted on any other
            // engine there is no notification-rule store to update, which is a "not
            // written for this engine" condition, not a client error.
            return Err(crate::scaffolded::Scaffolded::not_implemented(
                "UpdateNotificationRule (no state store on this engine)",
            ));
        };
        let mut store = state.lock();

        // Whether some rule of the ACCOUNT already holds the name this request asks for.
        // The name index is account-wide and is read with the store borrowed immutably,
        // so the question is asked before the rule is resolved for writing; what the
        // answer means for this request still depends on the name the rule itself holds,
        // which is compared below.
        let new_name_is_taken = input
            .name
            .as_deref()
            .is_some_and(|name| store.rule_arn_named(name).is_some());

        // ONE region-scoped lookup, through the accessor every handler in this crate that
        // mutates a stored rule resolves it with: every write below is on the very rule
        // the region predicate admitted, so no write can drift away from it. A rule this
        // region does not hold is not found.
        let (arn, previous_name, removed) = {
            let Some(rule) = store.rule_in_region_mut(&region, &input.arn) else {
                // This operation names the missing rule by the ID its ARN carries.
                return Err(UpdateNotificationRuleErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: Some(st::no_rule_with_identifier(st::rule_id_of_arn(&input.arn))),
                    },
                )
                .into());
            };

            // Rule names stay unique within the ACCOUNT, so a rename onto a name another
            // rule holds — in this region or any other — is refused rather than silently
            // shadowing it.
            if let Some(name) = input.name.as_deref() {
                if name != rule.name && new_name_is_taken {
                    // The name-uniqueness refusal states the class's one text and nothing
                    // of the request: `Name` is `@sensitive`, and the rule that holds the
                    // name is a resource this caller did not name. Only the SHAPE differs
                    // from the create path, which models a conflict error this operation
                    // does not.
                    return Err(invalid(st::RULE_NAME_ALREADY_IN_USE));
                }
            }

            // The addresses a replacing `Targets` list drops, read off what the rule still
            // holds before that list replaces them.
            let removed: Vec<String> = match &new_targets {
                Some(targets) => rule
                    .targets
                    .iter()
                    .filter(|existing| {
                        !targets
                            .iter()
                            .any(|target| target.target_address == existing.target_address)
                    })
                    .map(|existing| existing.target_address.clone())
                    .collect(),
                None => Vec::new(),
            };
            let arn = rule.arn.clone();
            let previous_name = rule.name.clone();

            let mut modified = false;
            if let Some(name) = input.name.clone() {
                if rule.name != name {
                    rule.name = name;
                    modified = true;
                }
            }
            if let Some(status) = input.status.clone() {
                if rule.status != status {
                    rule.status = status;
                    modified = true;
                }
            }
            if let Some(detail_type) = input.detail_type.clone() {
                if rule.detail_type != detail_type {
                    rule.detail_type = detail_type;
                    modified = true;
                }
            }
            if let Some(event_type_ids) = input.event_type_ids.clone() {
                if rule.event_type_ids != event_type_ids {
                    rule.event_type_ids = event_type_ids;
                    modified = true;
                }
            }
            if let Some(targets) = new_targets.clone() {
                if rule.targets != targets {
                    rule.targets = targets;
                    modified = true;
                }
            }
            // Updating MODIFIES the rule, so a call that leaves it holding something
            // different moves the instant the rule reports as the one it was most
            // recently updated at — the same step every other mutator of a stored rule
            // in this crate takes. A call that only re-states what the rule already
            // holds (or names no member at all) modified nothing, so it leaves that
            // instant alone too, which is what keeps a repeated request at the same
            // state.
            if modified {
                rule.last_modified_timestamp = st::now_timestamp();
            }
            (arn, previous_name, removed)
        };

        if let Some(name) = input.name.clone() {
            if name != previous_name {
                store.release_rule_name(&previous_name);
                store.claim_rule_name(&name, &arn);
            }
        }
        for address in removed {
            store.unregister_target(&arn, &address);
        }
        for target in new_targets.into_iter().flatten() {
            store.register_target(&arn, &target);
        }

        Ok(UpdateNotificationRuleOutput {})
    }
}
