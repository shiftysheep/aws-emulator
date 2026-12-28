// SPDX-License-Identifier: CC0-1.0

//! @op GetAutomatedReasoningPolicyNextScenario
//!
//! Reports the NEXT test scenario of a stored Automated Reasoning policy build workflow out of
//! [`crate::state`]: the first scenario of the set that build generated
//! ([`crate::state::AutomatedReasoningPolicyBuildWorkflowRecord::generated_scenarios`]) that
//! the workflow's annotation set carries no feedback about
//! ([`crate::state::next_unanswered_scenario`]), beside the policy the workflow builds.
//!
//! A REPORTING operation, and `@readonly` in the model: it writes nothing of its own, and the
//! one write it makes through the store is the status transition the build workflow's own clock
//! had already made due, which every read of that workflow materialises
//! ([`crate::state::AutomatedReasoningPolicyBuildWorkflowRecord::settle`]). Two reads taken
//! with one annotation set therefore report ONE scenario: what moves the interactive refinement
//! loop on is the caller's own write of scenario feedback, not the fact that it asked.
//!
//! The scenario is addressed by the PAIR: an ARN naming no policy of this account, and an id no
//! start minted under that policy, are refused with `ResourceNotFoundException` — the policy in
//! the sentence this service answers each policy miss with, the workflow in the sentence the
//! surfaces that put a workflow to WORK answer
//! ([`crate::state::REQUEST_BUILD_WORKFLOW_NOT_FOUND`]) — and so is a workflow that published no
//! scenario assets at all, which is refused with the sentence that states how scenarios are
//! produced ([`crate::state::AUTOMATED_REASONING_POLICY_NO_SCENARIOS`]). A set the caller has
//! answered every scenario of is not a miss: `scenario` is an OPTIONAL output member, so an
//! exhausted set is reported as the 200 carrying no scenario.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `GetAutomatedReasoningPolicyNextScenario`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json")
//! ```
//!
//! Retrieves the next test scenario for validating an Automated Reasoning policy. This is
//! used during the interactive policy refinement process to test policy behavior.
//!
//! ## Input
//!
//! * `buildWorkflowId` (AutomatedReasoningPolicyBuildWorkflowId, len ..36, pattern
//!   ^[a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}$) **required**
//!   — The unique identifier of the build workflow associated with the test scenarios.
//! * `policyArn` (AutomatedReasoningPolicyArn, len 1..2048, pattern
//!   ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$)
//!   **required** — The Amazon Resource Name (ARN) of the Automated Reasoning policy for
//!   which you want to get the next test scenario.
//!
//! ## Output
//!
//! * `policyArn` (AutomatedReasoningPolicyArn, len 1..2048, pattern
//!   ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$)
//!   **required** — The Amazon Resource Name (ARN) of the Automated Reasoning policy.
//! * `scenario` (AutomatedReasoningPolicyScenario) — The next test scenario to validate,
//!   including the test expression and expected results.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The request is denied because of missing access
//!   permissions.
//! * `InternalServerException` (HTTP 500) — An internal server error occurred. Retry your
//!   request.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource Amazon Resource Name
//!   (ARN) was not found. Check the Amazon Resource Name (ARN) and try your request again.
//! * `ThrottlingException` (HTTP 429) — The number of requests exceeds the limit. Resubmit
//!   your request later.
//! * `ValidationException` (HTTP 400) — Input validation failed. Check your request
//!   parameters and retry the request.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `GetAutomatedReasoningPolicyNextScenarioError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `GetAutomatedReasoningPolicyNextScenarioError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.bedrock#GetAutomatedReasoningPolicyNextScenario")]
#[derive(Debug)]
pub enum GetAutomatedReasoningPolicyNextScenarioErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_automated_reasoning_policy_next_scenario::GetAutomatedReasoningPolicyNextScenarioError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type GetAutomatedReasoningPolicyNextScenarioError = crate::scaffolded::Scaffolded<GetAutomatedReasoningPolicyNextScenarioErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<GetAutomatedReasoningPolicyNextScenarioErrorModeled> for GetAutomatedReasoningPolicyNextScenarioError {
    fn from(modeled: GetAutomatedReasoningPolicyNextScenarioErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `GetAutomatedReasoningPolicyNextScenario` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct GetAutomatedReasoningPolicyNextScenario<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetAutomatedReasoningPolicyNextScenario<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetAutomatedReasoningPolicyNextScenario<Eng>
{
    type Input = GetAutomatedReasoningPolicyNextScenarioInput;
    type Output = GetAutomatedReasoningPolicyNextScenarioOutput;
    type Error = GetAutomatedReasoningPolicyNextScenarioError;

    const NAME: &'static str = "GetAutomatedReasoningPolicyNextScenario";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_AUTOMATED_REASONING_POLICY_NEXT_SCENARIO_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_AUTOMATED_REASONING_POLICY_NEXT_SCENARIO_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(
                GetAutomatedReasoningPolicyNextScenarioErrorModeled::InternalServerException(
                    InternalServerException {
                        message: Some(
                            "automated reasoning policy state is not available on this engine"
                                .to_string(),
                        ),
                    },
                )
                .into(),
            );
        };
        let now = ::std::time::SystemTime::now();
        let mut store = state.lock();

        // The policy ARN is matched as the caller spelled it, exactly as a read of the policy
        // itself matches it, and the workflow is then looked up under that policy — so an id
        // minted under another policy names no workflow here.
        if store
            .automated_reasoning_policy(&input.policy_arn)
            .is_none()
        {
            return Err(not_found(
                crate::state::AUTOMATED_REASONING_POLICY_NOT_FOUND,
            ));
        }
        let Some(workflow) = store.automated_reasoning_policy_build_workflow(
            &input.policy_arn,
            &input.build_workflow_id,
            now,
        ) else {
            return Err(not_found(
                crate::state::REQUEST_BUILD_WORKFLOW_NOT_FOUND,
            ));
        };

        // A build that generated no scenarios has none to report: a build of another kind, one
        // still running, and one whose policy definition states no rule all leave the workflow
        // without a scenario set, so the pair addresses no scenario at all and is refused as
        // the miss it is — unlike a set whose every scenario the caller has already answered,
        // which is the 200 carrying no `scenario`.
        let scenario = {
            let scenarios = workflow.generated_scenarios();
            if scenarios.is_empty() {
                return Err(not_found(
                    crate::state::AUTOMATED_REASONING_POLICY_NO_SCENARIOS,
                ));
            }
            crate::state::next_unanswered_scenario(scenarios, &workflow.annotations).cloned()
        };

        Ok(GetAutomatedReasoningPolicyNextScenarioOutput {
            policy_arn: workflow.policy_arn.clone(),
            scenario,
        })
    }
}

/// The modelled 404 this operation answers for a policy, a build workflow or a scenario set
/// this account holds none of — a scenario is addressed by the policy AND the workflow, so
/// either half missing is "the resource was not found", as is a workflow that published no
/// scenario assets. The wording belongs to the resource that is missing and to the surface
/// that reports it ([`crate::state::AUTOMATED_REASONING_POLICY_NOT_FOUND`],
/// [`crate::state::REQUEST_BUILD_WORKFLOW_NOT_FOUND`],
/// [`crate::state::AUTOMATED_REASONING_POLICY_NO_SCENARIOS`]), so a request addressing one is
/// refused with the same sentence wherever it came from.
fn not_found(message: &str) -> GetAutomatedReasoningPolicyNextScenarioError {
    GetAutomatedReasoningPolicyNextScenarioErrorModeled::ResourceNotFoundException(
        ResourceNotFoundException {
            message: Some(message.to_string()),
        },
    )
    .into()
}
