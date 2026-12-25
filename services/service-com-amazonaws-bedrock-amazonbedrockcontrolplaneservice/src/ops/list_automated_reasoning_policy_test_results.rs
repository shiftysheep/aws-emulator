// SPDX-License-Identifier: CC0-1.0

//! @op ListAutomatedReasoningPolicyTestResults
//!
//! Enumerates how each test of a policy has fared against ONE of its build workflows: the run
//! `StartAutomatedReasoningPolicyTestWorkflow` scheduled in [`crate::state`], reported as a
//! read of that one result reports it — the ONE mapping in
//! [`crate::state::automated_reasoning_policy_test_result`], so a listed result and a read
//! result agree member for member — and, for a test this build workflow has never run, the run
//! it has not had ([`crate::state::automated_reasoning_policy_test_result_not_started`]). So a
//! listing reports one result per test the policy holds, which is what tells a caller which of
//! them are still to run.
//!
//! A REPORTING operation (`@readonly`): the only write it makes is materialising the
//! completion the clock has already made due for each run it reports, which was owed at the
//! same instant even if nobody had called, so two reads after that instant report ONE
//! instant.
//!
//! The policy and the build workflow are resolved against the store exactly as a read of one
//! result resolves them, so a policy this account holds none of and an id no build workflow
//! of that policy carries are 404 `ResourceNotFoundException` rather than an empty listing:
//! a listing of nothing and a listing of a resource that does not exist are different
//! answers. The absent POLICY is worded as every LISTING of this resource and its children
//! words it ([`crate::state::AUTOMATED_REASONING_POLICY_NOT_FOUND_ON_LISTING`]) and the
//! absent BUILD WORKFLOW in the wording every call that NAMES one answers
//! ([`crate::state::REQUEST_BUILD_WORKFLOW_NOT_FOUND`]). A policy holding no test at all is
//! the empty listing.
//!
//! Pagination is a cursor over the total order the listing walks — the `testCaseId`, which is
//! unique within a policy — so a page resumes at the first test at or after the cursor
//! whatever was created or deleted in between, and the pages partition the tests with neither
//! a gap nor a repeat. `@paginated` names `nextToken`/`testResults`.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `ListAutomatedReasoningPolicyTestResults`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json")
//! ```
//!
//! Lists test results for an Automated Reasoning policy, showing how the policy performed
//! against various test scenarios and validation checks.
//!
//! ## Input
//!
//! * `buildWorkflowId` (AutomatedReasoningPolicyBuildWorkflowId, len ..36, pattern
//!   ^[a-f0-9]{8}-?[a-f0-9]{4}-?4[a-f0-9]{3}-?[89ab][a-f0-9]{3}-?[a-f0-9]{12}$) **required**
//!   — The unique identifier of the build workflow whose test results you want to list.
//! * `maxResults` (MaxResults, range 1..1000, default 25) **required** — The maximum number
//!   of test results to return in a single response. Valid range is 1-100.
//! * `nextToken` (PaginationToken, len 1..2048, pattern ^\S*$) — A pagination token from a
//!   previous request to continue listing test results from where the previous request left
//!   off.
//! * `policyArn` (AutomatedReasoningPolicyArn, len 1..2048, pattern
//!   ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$)
//!   **required** — The Amazon Resource Name (ARN) of the Automated Reasoning policy whose
//!   test results you want to list.
//!
//! ## Output
//!
//! * `nextToken` (PaginationToken, len 1..2048, pattern ^\S*$) — A pagination token to use in
//!   subsequent requests to retrieve additional test results.
//! * `testResults` (AutomatedReasoningPolicyTestList, len 0..5000) **required** — A list of
//!   test results, each containing information about how the policy performed on specific
//!   test scenarios.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — The request is denied because of missing access
//!   permissions.
//! * `InternalServerException` (HTTP 500) — An internal server error occurred. Retry your
//!   request.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource Amazon Resource Name
//!   (ARN) was not found. Check the Amazon Resource Name (ARN) and try your request again.
//! * `ServiceQuotaExceededException` (HTTP 400) — The number of requests exceeds the service
//!   quota. Resubmit your request later.
//! * `ThrottlingException` (HTTP 429) — The number of requests exceeds the limit. Resubmit
//!   your request later.
//! * `ValidationException` (HTTP 400) — Input validation failed. Check your request
//!   parameters and retry the request.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `ListAutomatedReasoningPolicyTestResultsError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListAutomatedReasoningPolicyTestResultsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.bedrock#ListAutomatedReasoningPolicyTestResults")]
#[derive(Debug)]
pub enum ListAutomatedReasoningPolicyTestResultsErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_automated_reasoning_policy_test_results::ListAutomatedReasoningPolicyTestResultsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListAutomatedReasoningPolicyTestResultsError = crate::scaffolded::Scaffolded<ListAutomatedReasoningPolicyTestResultsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListAutomatedReasoningPolicyTestResultsErrorModeled> for ListAutomatedReasoningPolicyTestResultsError {
    fn from(modeled: ListAutomatedReasoningPolicyTestResultsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListAutomatedReasoningPolicyTestResults` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListAutomatedReasoningPolicyTestResults<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListAutomatedReasoningPolicyTestResults<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

/// The largest page this listing answers with: `maxResults` is modelled `range 1..1000`, so
/// 1000 is the whole span a request can ask for — inside the `len 0..5000` its
/// `AutomatedReasoningPolicyTestList` admits
/// (`smithy_query(query="operation",operation="ListAutomatedReasoningPolicyTestResults")`).
const MAX_PAGE_SIZE: usize = 1000;

/// The page size a request that names none takes: the `maxResults` member's own modelled
/// `default`
/// (`smithy_query(query="operation",operation="ListAutomatedReasoningPolicyTestResults")`).
const DEFAULT_PAGE_SIZE: usize = 25;

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListAutomatedReasoningPolicyTestResults<Eng>
{
    type Input = ListAutomatedReasoningPolicyTestResultsInput;
    type Output = ListAutomatedReasoningPolicyTestResultsOutput;
    type Error = ListAutomatedReasoningPolicyTestResultsError;

    const NAME: &'static str = "ListAutomatedReasoningPolicyTestResults";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_AUTOMATED_REASONING_POLICY_TEST_RESULTS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_AUTOMATED_REASONING_POLICY_TEST_RESULTS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let _ = ctx;
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(
                ListAutomatedReasoningPolicyTestResultsErrorModeled::InternalServerException(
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

        // The policy ARN is matched as the caller spelled it, exactly as a read of one
        // result matches it, and the build workflow is then looked up under that policy, so
        // an id of another policy's workflow names nothing here. A LISTING words the absent
        // policy as a terminated sentence, which is the wording this service answers every
        // listing of this resource and its children with.
        if store.automated_reasoning_policy(&input.policy_arn).is_none() {
            return Err(not_found(
                crate::state::AUTOMATED_REASONING_POLICY_NOT_FOUND_ON_LISTING.to_string(),
            ));
        }
        if store
            .automated_reasoning_policy_build_workflow(
                &input.policy_arn,
                &input.build_workflow_id,
                now,
            )
            .is_none()
        {
            return Err(not_found(
                crate::state::REQUEST_BUILD_WORKFLOW_NOT_FOUND.to_string(),
            ));
        }

        // The status each run holds NOW is what this listing reports, so the completions
        // the clock has already made due are materialised before it reads them — the very
        // ones a read of each result would have materialised.
        store.settle_automated_reasoning_policy_test_runs(
            &input.policy_arn,
            &input.build_workflow_id,
            now,
        );

        // Every test the policy holds, in the `testCaseId` order the store keeps them in:
        // the run of that test against this build workflow when a test workflow has
        // scheduled one, reported through the ONE projection a read of a single result
        // reports, and otherwise the test as the run it has not had. A listing of a build
        // workflow's results therefore reports every test, so a caller sees which of them
        // this build workflow has yet to run.
        let runs: ::std::collections::BTreeMap<
            &str,
            &crate::state::AutomatedReasoningPolicyTestRunRecord,
        > = store
            .automated_reasoning_policy_test_runs_of(&input.policy_arn, &input.build_workflow_id)
            .into_iter()
            .map(|run| (run.test_case_id.as_str(), run))
            .collect();
        let mut rows: Vec<(String, AutomatedReasoningPolicyTestResult)> = store
            .automated_reasoning_policy_test_cases_of(&input.policy_arn)
            .into_iter()
            .map(|test_case| {
                let result = match runs.get(test_case.id.as_str()) {
                    Some(run) => {
                        crate::state::automated_reasoning_policy_test_result(run, test_case)
                    }
                    None => crate::state::automated_reasoning_policy_test_result_not_started(
                        &input.policy_arn,
                        test_case,
                    ),
                };
                (test_case.id.clone(), result)
            })
            .collect();

        if let Some(token) = input.next_token.as_deref() {
            if !crate::state::test_case_cursor_belongs(token) {
                return Err(
                    ListAutomatedReasoningPolicyTestResultsErrorModeled::ValidationException(
                        ValidationException {
                            message: Some(
                                crate::state::invalid_pagination_token_message(Self::NAME)
                                    .to_string(),
                            ),
                        },
                    )
                    .into(),
                );
            }
            // A well-formed cursor names a POSITION in the id order, so a page resumes at
            // the first run at or after it whatever happened in between.
            rows.retain(|(cursor, _)| cursor.as_str() >= token);
        }

        // An absent `maxResults` arrives as the member's own modelled default, and
        // anything the constraint walk admitted is already inside the modelled range; the
        // clamp is the shape every list operation of this crate computes a page size with.
        let page_size = usize::try_from(input.max_results)
            .unwrap_or(DEFAULT_PAGE_SIZE)
            .clamp(1, MAX_PAGE_SIZE);
        // The run the next page starts on IS the next page's cursor, so the pages partition
        // the listing with neither a gap nor a repeat.
        let next_token = rows.get(page_size).map(|(cursor, _)| cursor.clone());
        rows.truncate(page_size);

        Ok(ListAutomatedReasoningPolicyTestResultsOutput {
            test_results: rows.into_iter().map(|(_, result)| result).collect(),
            next_token,
        })
    }
}

/// The modelled 404 this operation answers for a policy or a build workflow this store holds
/// none of — a listing of a build workflow's results is addressed by the PAIR, so either one
/// missing is "the resource was not found".
fn not_found(message: String) -> ListAutomatedReasoningPolicyTestResultsError {
    ListAutomatedReasoningPolicyTestResultsErrorModeled::ResourceNotFoundException(
        ResourceNotFoundException {
            message: Some(message),
        },
    )
    .into()
}
