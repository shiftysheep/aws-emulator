// SPDX-License-Identifier: CC0-1.0

//! @op ListAutomatedReasoningPolicies
//!
//! Reports the Automated Reasoning policy revisions of [`crate::state`] as summaries:
//! filtered, sorted and paged, each read out of the stored record, so a policy
//! `CreateAutomatedReasoningPolicy` minted is listed here exactly as
//! `GetAutomatedReasoningPolicy` reads it back.
//!
//! WHICH revisions are in scope is the `policyArn` filter's rule:
//!
//! * no filter — the WORKING DRAFT of every policy of the signing region, as `policyArn`
//!   documents ("If not provided, the DRAFT versions for all policies are listed"). An
//!   `AutomatedReasoningPolicyArn` carries a region, so a policy of another region belongs
//!   to another account-region's listing.
//! * an unversioned ARN — the revisions of the one policy it names: its working draft and
//!   every numbered version cut from that draft.
//! * an ARN carrying the `:<version>` suffix the shape admits — that one version.
//!
//! An ARN this account holds no such revision under is refused with
//! `ResourceNotFoundException` rather than answered as an empty listing. WHICH sentence
//! that refusal carries is this operation's own: Amazon Bedrock words the absent policy per
//! operation, so the listing answers
//! [`crate::state::AUTOMATED_REASONING_POLICY_NOT_FOUND_ON_LISTING`] where a read of one
//! policy answers [`crate::state::AUTOMATED_REASONING_POLICY_NOT_FOUND`]. The missing
//! VERSION of a policy that IS there is the one sentence every operation reports it in
//! ([`crate::state::AUTOMATED_REASONING_POLICY_VERSION_NOT_FOUND`]).
//!
//! The listing is ordered by `(createdAt, policyArn)` — a TOTAL order, which is what lets
//! its pages partition the revisions — and `nextToken` is the cursor of the LAST row the
//! page reported, so the next page resumes after it and the pages carry neither a gap nor a
//! repeat. A page carries that token whenever it is FULL
//! ([`crate::state::page_continuation_token`]): a page holding the `maxResults` rows the
//! caller asked for is not a page this listing can call the last, so the walk learns from
//! the NEXT page whether anything followed, and ends on the first page shorter than
//! `maxResults` — which may be empty. This operation only REPORTS (`@readonly`): it writes
//! nothing.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `ListAutomatedReasoningPolicies`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json")
//! ```
//!
//! Lists all Automated Reasoning policies in your account, with optional filtering by
//! policy ARN. This helps you manage and discover existing policies.
//!
//! ## Input
//!
//! * `maxResults` (MaxResults, range 1..1000, default 25) **required** — The maximum number
//!   of policies to return in a single call.
//! * `nextToken` (PaginationToken, len 1..2048, pattern ^\S*$) — The pagination token from a
//!   previous request to retrieve the next page of results.
//! * `policyArn` (AutomatedReasoningPolicyArn, len 1..2048, pattern
//!   ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:automated-reasoning-policy/[a-z0-9]{12}(:([1-9][0-9]{0,11}))?$)
//!   — Optional filter to list only the policy versions with the specified Amazon Resource
//!   Name (ARN). If not provided, the DRAFT versions for all policies are listed.
//!
//! ## Output
//!
//! * `automatedReasoningPolicySummaries` (AutomatedReasoningPolicySummaries, len 0..1000)
//!   **required** — A list of Automated Reasoning policy summaries.
//! * `nextToken` (PaginationToken, len 1..2048, pattern ^\S*$) — The pagination token to use
//!   in a subsequent request to retrieve the next page of results.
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
// `ListAutomatedReasoningPoliciesError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `ListAutomatedReasoningPoliciesError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.bedrock#ListAutomatedReasoningPolicies")]
#[derive(Debug)]
pub enum ListAutomatedReasoningPoliciesErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
    ValidationException(ValidationException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::list_automated_reasoning_policies::ListAutomatedReasoningPoliciesError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type ListAutomatedReasoningPoliciesError = crate::scaffolded::Scaffolded<ListAutomatedReasoningPoliciesErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<ListAutomatedReasoningPoliciesErrorModeled> for ListAutomatedReasoningPoliciesError {
    fn from(modeled: ListAutomatedReasoningPoliciesErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `ListAutomatedReasoningPolicies` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct ListAutomatedReasoningPolicies<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ListAutomatedReasoningPolicies<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

/// The largest page this listing answers with: `AutomatedReasoningPolicySummaries` is
/// modelled `len 0..1000` and `maxResults` `range 1..1000`, so 1000 is the whole span
/// either admits.
const MAX_PAGE_SIZE: usize = 1000;

/// The page size a request that names none takes: the `maxResults` member's own modelled
/// `default` (`smithy_query(query="operation",operation="ListAutomatedReasoningPolicies")`).
const DEFAULT_PAGE_SIZE: usize = 25;

/// How a policy's WORKING DRAFT is summarised: the identity and instants a read of the
/// policy's unversioned ARN reports, minus the members the summary does not model.
fn draft_summary(
    policy: &crate::state::AutomatedReasoningPolicyRecord,
) -> AutomatedReasoningPolicySummary {
    AutomatedReasoningPolicySummary {
        policy_arn: policy.arn.clone(),
        name: policy.name.clone(),
        description: policy.description.clone(),
        // The unversioned ARN names the policy's working version, which the create
        // documents as always DRAFT.
        version: crate::state::DRAFT_VERSION.to_string(),
        policy_id: policy.id.clone(),
        created_at: crate::state::date_time(policy.created_at),
        updated_at: crate::state::date_time(policy.updated_at),
    }
}

/// How a policy's working draft is summarised in the UNFILTERED listing: [`draft_summary`],
/// dated by the LATEST VERSION cut from that draft where the policy has cut one.
///
/// RECORDED behaviour: the listing of every policy reports each one as of its newest REVISION —
/// the instant the latest version was cut — while a read of the draft and the listing SCOPED to
/// one policy's ARN report the draft's own last write, which cutting a version is not (the
/// version freezes a copy and leaves the draft as it was). A client that lists to find a policy
/// therefore learns when that policy last produced a version, and one that reads it learns when
/// its draft was last written; the two instants are the same for a policy that has cut none.
fn latest_revision_dated_summary(
    policy: &crate::state::AutomatedReasoningPolicyRecord,
) -> AutomatedReasoningPolicySummary {
    let mut summary = draft_summary(policy);
    if let Some(latest) = policy.versions.values().next_back() {
        summary.updated_at = crate::state::date_time(latest.created_at);
    }
    summary
}

/// How one NUMBERED version is summarised: the snapshot it froze, under its own versioned
/// ARN, with the policy's `policyId` — a version is a revision of that one policy. Nothing
/// rewrites a version, so the instant it was cut is also its last update.
fn version_summary(
    policy: &crate::state::AutomatedReasoningPolicyRecord,
    version: &crate::state::AutomatedReasoningPolicyVersionRecord,
) -> AutomatedReasoningPolicySummary {
    AutomatedReasoningPolicySummary {
        policy_arn: version.arn.clone(),
        name: version.name.clone(),
        description: version.description.clone(),
        version: version.version.to_string(),
        policy_id: policy.id.clone(),
        created_at: crate::state::date_time(version.created_at),
        updated_at: crate::state::date_time(version.created_at),
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for ListAutomatedReasoningPolicies<Eng>
{
    type Input = ListAutomatedReasoningPoliciesInput;
    type Output = ListAutomatedReasoningPoliciesOutput;
    type Error = ListAutomatedReasoningPoliciesError;

    const NAME: &'static str = "ListAutomatedReasoningPolicies";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_AUTOMATED_REASONING_POLICIES_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::LIST_AUTOMATED_REASONING_POLICIES_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(
                ListAutomatedReasoningPoliciesErrorModeled::InternalServerException(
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
        let region = crate::state::request_region(ctx.parts());
        let store = state.lock();

        let mut rows: Vec<(String, AutomatedReasoningPolicySummary)> = match input
            .policy_arn
            .as_deref()
        {
            // The filter names ONE policy, resolved as the caller spelled it exactly as a
            // read of that policy resolves it: a revision this account holds none of is
            // refused rather than reported as an empty listing.
            Some(policy_arn) => {
                let Some((policy, version)) =
                    store.automated_reasoning_policy_revision(policy_arn)
                else {
                    // Whether the refusal reports the missing version or the missing policy
                    // is the store's own rule — which half of the ARN resolved to nothing —
                    // and the sentence it words the missing POLICY in is THIS operation's,
                    // which is not the sentence a read of one policy answers.
                    return Err(
                        ListAutomatedReasoningPoliciesErrorModeled::ResourceNotFoundException(
                            ResourceNotFoundException {
                                message: Some(
                                    store.automated_reasoning_policy_listing_not_found_message(
                                        policy_arn,
                                    ),
                                ),
                            },
                        )
                        .into(),
                    );
                };
                match version {
                    // A versioned ARN names exactly one revision, so the listing holds
                    // exactly that one.
                    Some(version) => vec![(
                        crate::state::listing_cursor(version.created_at, &version.arn),
                        version_summary(policy, version),
                    )],
                    // An unversioned ARN names the policy itself: its working draft, and
                    // every version cut from that draft.
                    None => ::std::iter::once((
                        crate::state::listing_cursor(policy.created_at, &policy.arn),
                        draft_summary(policy),
                    ))
                    .chain(policy.versions.values().map(|version| {
                        (
                            crate::state::listing_cursor(version.created_at, &version.arn),
                            version_summary(policy, version),
                        )
                    }))
                    .collect(),
                }
            }
            // No filter: the working draft of every policy of this region, and no numbered
            // version of any of them — each dated by the latest version cut from it
            // ([`latest_revision_dated_summary`]).
            None => store
                .automated_reasoning_policies
                .values()
                .filter(|policy| policy.region == region)
                .map(|policy| {
                    (
                        crate::state::listing_cursor(policy.created_at, &policy.arn),
                        latest_revision_dated_summary(policy),
                    )
                })
                .collect(),
        };
        // The cursor's leading half IS the instant the revision was created and its
        // trailing half is that revision's own ARN, so byte order over cursors is the
        // `(createdAt, policyArn)` order this listing walks — a TOTAL order, which is what
        // lets its pages partition the revisions.
        rows.sort_by(|(left, _), (right, _)| left.cmp(right));

        if let Some(token) = input.next_token.as_deref() {
            if !crate::state::cursor_belongs(token) {
                return Err(
                    ListAutomatedReasoningPoliciesErrorModeled::ValidationException(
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
            // A well-formed cursor names a POSITION in that order, so a page resumes at the
            // first revision AFTER the row the previous page ended on, whatever happened to
            // that row in between.
            rows.retain(|(cursor, _)| crate::state::resumes_after(cursor, token));
        }

        // An absent `maxResults` arrives as the member's own modelled default, and anything
        // the constraint walk admitted is already inside the modelled range; the clamp is
        // the shape every list operation of this crate computes a page size with.
        let page_size = usize::try_from(input.max_results)
            .unwrap_or(DEFAULT_PAGE_SIZE)
            .clamp(1, MAX_PAGE_SIZE);
        // The revision the page ENDS on is the position the next page resumes after, so the
        // pages partition the listing with neither a gap nor a repeat — handed back whenever
        // this page is full, because a full page is not one this listing can report as the
        // last.
        rows.truncate(page_size);
        let next_token = crate::state::page_continuation_token(
            rows.last().map(|(cursor, _)| cursor.as_str()),
            rows.len(),
            page_size,
        );

        Ok(ListAutomatedReasoningPoliciesOutput {
            automated_reasoning_policy_summaries: rows
                .into_iter()
                .map(|(_, summary)| summary)
                .collect(),
            next_token,
        })
    }
}

#[cfg(test)]
mod summary_instant_fraction {
    //! The FRACTION the two instants of a policy summary are written with, pinned at the
    //! seam this listing reports them through: the summary projection
    //! ([`super::draft_summary`] / [`super::version_summary`]) followed by the rendering
    //! every `@timestampFormat("date-time")` member's text is written by
    //! (`crate::ops::types::date_time_wire::date_time_text`).
    //!
    //! # The rule under test
    //!
    //! A member reporting an instant this service RECORDED is written as a UTC RFC 3339
    //! instant naming whole MILLISECONDS, so its fractional-second part is at most three
    //! digits wide — never the finer reading of whatever clock the instant was taken from,
    //! which a strict RFC 3339 reader either refuses or silently shortens, and which a client
    //! comparing the value with the one another call reported for the same resource can then
    //! never match. `createdAt` and `updatedAt` of `AutomatedReasoningPolicySummary` are
    //! `@required` Timestamp members carrying that format
    //! (`smithy_query(query="shape",shape="AutomatedReasoningPolicySummary")`), so every
    //! enumerating client parses both.
    //!
    //! # What the table generalises over
    //!
    //! 1. The sub-second offset the STORED record holds, over the shared table of offsets
    //!    spanning the span a millisecond truncation can move (`crate::state`'s
    //!    `recorded_instant_fixture`), crossed with the whole second the instant sits at,
    //!    from the epoch to past this century, so no row depends on the host's clock.
    //! 2. The two summary projections this listing reports a row through: the policy's
    //!    WORKING DRAFT and one NUMBERED version cut from it.
    //! 3. The two members, held at DIFFERENT instants on the draft, so a projection that
    //!    reported one member's instant under the other's name is caught as well.
    //!
    //! `tests/all/recorded_instant_precision.rs` and `tests/all/served_instant_fraction.rs`
    //! drive the same rule over the HTTP response of this listing and of the other families
    //! that report such a member.

    use ::std::collections::{BTreeMap, HashMap};
    use ::std::time::{Duration, SystemTime};

    use crate::ops::types::date_time_wire::date_time_text;
    // The offsets, and the reader every assertion of the rule shares, live beside the
    // projection they are about (`crate::state::date_time`), so the two test modules driving
    // this one rule cannot drift apart.
    use crate::state::recorded_instant_fixture::{assert_millisecond_instant, OFFSETS, SECONDS};
    use crate::state::{
        automated_reasoning_policy_arn, automated_reasoning_policy_version_arn,
        AutomatedReasoningPolicyRecord, AutomatedReasoningPolicyVersionRecord,
    };

    /// The region the stored policy of a row belongs to, which its ARN also carries.
    const REGION: &str = "us-west-2";

    /// How much later than its creation the draft of a row was last written, so the two
    /// members of one summary never report the same instant.
    const UPDATED_AFTER: Duration = Duration::from_secs(7);

    /// A stored policy whose draft was created at `created_at` and last written at
    /// `updated_at`, carrying one numbered version cut at `created_at`.
    ///
    /// The identity is DERIVED from the row's own instant — `policyId` is
    /// `^[a-z0-9]{12}$`, and the ARN is minted by the one builder every handler of this
    /// family addresses a policy with — so no row shares another's identity and none of them
    /// is a value read off a recording. Only the identity and the instants matter to the
    /// rule: the members the summary does not report are left as a policy created with none
    /// of them holds them.
    fn stored_policy(
        created_at: SystemTime,
        updated_at: SystemTime,
        id: &str,
    ) -> AutomatedReasoningPolicyRecord {
        let arn = automated_reasoning_policy_arn(REGION, id);
        let mut versions = BTreeMap::new();
        versions.insert(
            1,
            AutomatedReasoningPolicyVersionRecord {
                arn: automated_reasoning_policy_version_arn(&arn, 1),
                version: 1,
                name: format!("summary-instant-policy-{id}"),
                description: None,
                definition: None,
                definition_hash: String::new(),
                tags: Vec::new(),
                created_at,
            },
        );
        AutomatedReasoningPolicyRecord {
            arn,
            id: id.to_string(),
            name: format!("summary-instant-policy-{id}"),
            region: REGION.to_string(),
            description: None,
            definition: None,
            definition_hash: String::new(),
            kms_key_arn: None,
            kms_grants: Vec::new(),
            tags: Vec::new(),
            created_at,
            updated_at,
            versions,
            version_tokens: HashMap::new(),
            next_version: 2,
        }
    }

    /// Assert the member `member` of a summary, reported as `value`, is written as a UTC RFC
    /// 3339 instant of at most millisecond width naming `expected_millis`.
    fn assert_reports_millis(
        case: &str,
        member: &str,
        value: &::aws_smithy_types::DateTime,
        expected_millis: i128,
    ) {
        let text = date_time_text(value)
            .unwrap_or_else(|error| panic!("case {case} / {member}: must render: {error}"));
        let reported = assert_millisecond_instant(&format!("{case} / {member}"), &text);
        assert_eq!(
            reported, expected_millis,
            "case {case} / {member}: expected the instant {expected_millis} ms after the epoch, \
             got {text:?} ({reported} ms)"
        );
    }

    #[test]
    fn a_policy_summary_reports_its_instants_at_whole_milliseconds() {
        for (second_case, seconds) in SECONDS {
            for row in OFFSETS {
                let case = format!("{second_case} / {}", row.case);
                let created_at = row.stored(*seconds);
                let updated_at = created_at + UPDATED_AFTER;
                // A `policyId` of this row's own instant: `^[a-z0-9]{12}$`, so the twelve
                // hexadecimal digits of the second and the offset it stands for.
                let id = format!("{:012x}", *seconds + u64::from(row.nanos));
                let policy = stored_policy(created_at, updated_at, &id);
                let created_millis = row.served_millis(*seconds);
                let updated_millis =
                    created_millis + i128::from(UPDATED_AFTER.as_secs()) * 1_000;

                let draft = super::draft_summary(&policy);
                assert_reports_millis(
                    &format!("{case} / the working draft"),
                    "createdAt",
                    &draft.created_at,
                    created_millis,
                );
                assert_reports_millis(
                    &format!("{case} / the working draft"),
                    "updatedAt",
                    &draft.updated_at,
                    updated_millis,
                );

                let version = policy
                    .version(1)
                    .unwrap_or_else(|| panic!("case {case}: the policy holds version 1"));
                let cut = super::version_summary(&policy, version);
                // Nothing rewrites a version, so the instant it was cut at is also the last
                // update it reports: both members name the creation instant.
                assert_reports_millis(
                    &format!("{case} / the numbered version"),
                    "createdAt",
                    &cut.created_at,
                    created_millis,
                );
                assert_reports_millis(
                    &format!("{case} / the numbered version"),
                    "updatedAt",
                    &cut.updated_at,
                    created_millis,
                );
            }
        }
    }
}
