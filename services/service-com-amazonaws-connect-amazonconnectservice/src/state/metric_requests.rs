// SPDX-License-Identifier: CC0-1.0

//! The rules a metric request's own members are held to, and the sentences Amazon Connect
//! states for them.
//!
//! One concern, so one file: the real-time and the historical metric endpoints share the
//! grouping rule, and a rule stated once cannot drift between them. The rules here are the ones
//! the service states in ITS OWN words, so they are applied by the handler rather than at the
//! request boundary (`skip_validation` in `crate::ops::types`), which can only report the member
//! path and the rule it broke:
//!
//! * the number of dimensions a metric request may aggregate by ([`groupings_refusal`],
//!   [`groupings_v2_refusal`]), which the service answers with the sentence it publishes for
//!   that endpoint's limit;
//! * the resources a v1 metric request's filter has to name ([`queue_filter_refusal`],
//!   [`current_queue_filter_refusal`]) — the queue the historical endpoint narrows by, or the
//!   queue OR routing profile (one of the two, never both) the real-time endpoint does, each
//!   endpoint answering the whole-sentence wording it publishes for its own rule;
//! * how MANY of them it may name ([`filter_resource_refusal`]), which is the maximum each
//!   resource list's own member declares, and which CHANNELS it may narrow by
//!   ([`channel_filter_refusal`]), which is the set both endpoints publish — a subset of the one
//!   the model's enum admits — each refused by naming the kind of resource or the channel the
//!   request has to correct; and the queue a routing-step-expression filter has to be accompanied
//!   by ([`routing_step_expression_refusal`]);
//! * the filter list a metric request narrows by ([`filters_refusal`]) — a list that names the
//!   same key twice is refused by NAMING that key, a rule the model states only in prose and one
//!   the service checks ahead of the list's own modelled bound, so a caller repeating a key is
//!   told to de-duplicate rather than to shorten its list.
//!
//! A member value the model itself rules out — a grouping outside the set its enum declares — is
//! a body this service could not read, worded by [`super::invalid_request_body`] like every
//! other such refusal, because the handler is where that value now arrives.

use std::collections::BTreeSet;

use crate::ops::types::{
    FilterV2, Filters, InvalidParameterException, InvalidRequestException, GROUPING_VALUES,
};

use super::invalid_request_body;

/// The modelled `@length` maximum of `com.amazonaws.connect#Groupings`
/// (`smithy_query(query="shape",shape="Groupings")` -> length min 0 max 2): how many dimensions
/// one metric request may aggregate by. It is the LIMIT the sentence below publishes, not a
/// value read off any one request.
pub const GROUPINGS_MAXIMUM: usize = 2;

/// Which of a metric operation's two modelled 400s a refusal of its request members is, so the
/// rule and the order its halves are applied in live here and every endpoint that applies them
/// answers the same class for the same cause.
#[derive(Debug)]
pub enum MetricRequestRefusal {
    /// A value the model itself rules out: the body this service could not read.
    Request(InvalidRequestException),
    /// A limit this service publishes its own sentence for: the parameter that broke it.
    Parameter(InvalidParameterException),
}

/// Connect's refusal for a metric request that asks to aggregate by more dimensions than it
/// admits: the modelled `InvalidParameterException` (HTTP 400) carrying
/// `You can specify a maximum of <n> groupings.`
///
/// Fixed text whose one variable part is [`GROUPINGS_MAXIMUM`], the member's own modelled bound
/// — nothing the request carried is quoted back, neither the grouping list's length nor any
/// value in it.
pub fn too_many_groupings() -> InvalidParameterException {
    InvalidParameterException {
        message: Some(format!(
            "You can specify a maximum of {GROUPINGS_MAXIMUM} groupings."
        )),
    }
}

/// How a metric operation judges the grouping list a request carries, or `None` for a list it
/// can aggregate by.
///
/// A value outside the set the model declares for a grouping is not one this service can read at
/// all, so the whole body is reported as the thing it could not read; a readable list longer
/// than the bound is the limit's own sentence. In that order, because a value the service cannot
/// read is not a value it can count towards a limit.
pub fn groupings_refusal(groupings: Option<&[String]>) -> Option<MetricRequestRefusal> {
    let groupings = groupings?;
    if groupings
        .iter()
        .any(|grouping| !GROUPING_VALUES.contains(&grouping.as_str()))
    {
        return Some(MetricRequestRefusal::Request(invalid_request_body()));
    }
    (groupings.len() > GROUPINGS_MAXIMUM)
        .then(|| MetricRequestRefusal::Parameter(too_many_groupings()))
}

/// The modelled `@length` maximum of `com.amazonaws.connect#GroupingsV2`
/// (`smithy_query(query="shape",shape="GroupingsV2")` -> length min 0 max 4): how many
/// dimensions the v2 metric endpoint may aggregate by. Its member targets an unconstrained
/// string (`GroupingV2`), so the count is the whole rule for that list.
pub const GROUPINGS_V2_MAXIMUM: usize = 4;

/// Connect's refusal for a v2 metric request that asks to aggregate by more dimensions than that
/// endpoint admits: the modelled `InvalidParameterException` (HTTP 400) carrying
/// `You exceeded the maximum of groupings allowed.`
///
/// Entirely fixed text, with no variable part at all — the limit is not spelled out and neither
/// the list's length nor any value in it is quoted back. It is a DIFFERENT sentence from
/// [`too_many_groupings`], which the v1 endpoints state for their own smaller limit; the two are
/// not interchangeable.
pub fn too_many_groupings_v2() -> InvalidParameterException {
    InvalidParameterException {
        message: Some(TOO_MANY_GROUPINGS_V2_MESSAGE.to_string()),
    }
}

/// See [`too_many_groupings_v2`].
pub const TOO_MANY_GROUPINGS_V2_MESSAGE: &str = "You exceeded the maximum of groupings allowed.";

/// How the v2 metric endpoint judges the grouping list a request carries, or `None` for a list it
/// can aggregate by: the count alone, because that list's member admits any string.
pub fn groupings_v2_refusal(groupings: Option<&[String]>) -> Option<InvalidParameterException> {
    let groupings = groupings?;
    (groupings.len() > GROUPINGS_V2_MAXIMUM).then(too_many_groupings_v2)
}

/// Connect's refusal for a metric a report cannot be ORDERED by: the modelled
/// `InvalidParameterException` (HTTP 400) carrying `The metric name <metric> is not valid for
/// sorting.`
///
/// Fixed text (`The metric name `, ` is not valid for sorting.`) plus one variable part — the
/// metric the criterion named, taken from the request, because WHICH metric to drop from the
/// order is the thing the caller has to correct and the request may name only one. The metric is
/// a member of the set the model's own enum declares, so the sentence quotes a value this service
/// publishes rather than arbitrary caller input.
pub fn metric_not_valid_for_sorting(metric: &str) -> InvalidParameterException {
    InvalidParameterException {
        message: Some(format!("The metric name {metric} is not valid for sorting.")),
    }
}

/// Connect's refusal, on the metric endpoints, for a page size past the ceiling its member's
/// modelled `@range` declares: the modelled `InvalidParameterException` (HTTP 400) carrying
/// `Requesting maxResults is breaching the upper limit: <maximum>`.
///
/// Fixed text whose one variable part is that member's own modelled maximum — the limit the
/// request broke — and never the value the caller asked for. It is a DIFFERENT sentence from the
/// one the newer plane's listings state for their own ceiling
/// ([`super::max_results_above_maximum`]): an endpoint states the sentence its own wire carries,
/// and the two are not interchangeable.
pub fn max_results_above_upper_limit(maximum: i32) -> InvalidParameterException {
    InvalidParameterException {
        message: Some(format!(
            "Requesting maxResults is breaching the upper limit: {maximum}"
        )),
    }
}

/// The path the validation envelope names a metric request's page-size member by: the member in
/// lowerCamel, which is how the layer in front of these handlers spells every member path it
/// reports.
pub const MAX_RESULTS_MEMBER_PATH: &str = "maxResults";

/// How the v1 metric endpoints judge the page size a request asks for, or `None` for one they can
/// cut a page at.
///
/// Both bounds are the member's own modelled `@range` (`MaxResult100`, range 1..100), and each END
/// is stated in the sentence this family's recorded refusals carry for it, which is why neither is
/// left to the request boundary (`skip_validation` on `MaxResults` in `crate::ops::types`):
///
/// * past the CEILING, the family's own published sentence
///   ([`max_results_above_upper_limit`]), which names that limit and nothing the caller sent — the
///   same sentence the user-data endpoint of this family states for the same bound
///   (`crate::ops::get_current_user_data`);
/// * below the FLOOR, the validation envelope naming the member path and the bound it broke
///   (`super::constraint_violation`), because this family states no sentence of its own for that
///   end.
///
/// Both travel under the modelled error these two endpoints word a parameter they cannot act on
/// with, which is the shape their recorded refusals name for a validation refusal as well
/// (`crate::service::wire::MODELLED_VALIDATION_ERROR_OPERATIONS`), so one request's fault is one
/// error class to a client whichever end of the range it broke.
#[must_use]
pub fn metric_page_size_refusal(max_results: Option<i32>) -> Option<InvalidParameterException> {
    let requested = max_results?;
    if requested < super::MAX_RESULT_100_MINIMUM {
        return Some(InvalidParameterException {
            message: Some(super::constraint_violation(
                MAX_RESULTS_MEMBER_PATH,
                &super::at_least_rule(super::MAX_RESULT_100_MINIMUM),
            )),
        });
    }
    (requested > super::MAX_RESULT_100_MAXIMUM)
        .then(|| max_results_above_upper_limit(super::MAX_RESULT_100_MAXIMUM))
}

/// Whether a filter list names anything at all: an absent list and an empty one narrow nothing,
/// so neither of them satisfies a rule that asks for a resource to be named.
///
/// Stated once here because both halves of the filter rule below, and the report each endpoint
/// narrows with it ([`super::historical_metrics`]), ask the same question of a list.
#[must_use]
pub(super) fn names_anything(values: Option<&Vec<String>>) -> bool {
    values.is_some_and(|values| !values.is_empty())
}

/// The `Message` Amazon Connect's HISTORICAL metric endpoint states for a `Filters` that names
/// no queue.
///
/// Entirely fixed text, with no variable part: it names the member the request has to add and
/// quotes nothing it carried. The rule is the one that endpoint's own `Filters` member publishes
/// — "The queues, up to 100, or channels, to use to filter the metrics returned. Metric data is
/// retrieved only for the resources associated with the queues or channels included in the
/// filter."
/// (`smithy_query(query="doc",shape="GetMetricDataRequest",member="Filters")`) — so the queue is
/// the one resource dimension it narrows by, and `Filters` is a member it requires, so a request
/// of its always includes a filter and always has to name a queue in it.
pub const QUEUE_REQUIRED_MESSAGE: &str =
    "You must include at least one QueueId when you include a Filter in your request.";

/// Connect's refusal for a historical metric request whose filter names no queue: the modelled
/// `InvalidParameterException` (HTTP 400) carrying [`QUEUE_REQUIRED_MESSAGE`].
///
/// The queue list is the parameter the caller has to correct, so the refusal is the parameter
/// class these endpoints answer for a member they cannot act on rather than the invalid
/// REQUEST one, which they reserve for a body they could not read at all.
#[must_use]
pub fn queue_required() -> InvalidParameterException {
    InvalidParameterException {
        message: Some(QUEUE_REQUIRED_MESSAGE.to_string()),
    }
}

/// How the historical metric operation judges the queues its request's `Filters` names, or `None`
/// for a filter that names at least one.
///
/// A filter holding an empty queue list names no queue either — the list's own modelled
/// `@length` minimum refuses that at the request boundary, so this is the same rule stated
/// once for every way the filter can reach the handler without a queue.
#[must_use]
pub fn queue_filter_refusal(filters: &Filters) -> Option<InvalidParameterException> {
    (!names_anything(filters.queues.as_ref())).then(queue_required)
}

/// The `Message` Amazon Connect's REAL-TIME metric endpoint states for a `Filters` that names
/// neither of the two resource dimensions that endpoint narrows metrics by.
///
/// Entirely fixed text, with no variable part: it names the two dimensions either of which
/// satisfies the rule and quotes nothing the request carried — no instance id, no queue, no
/// member path and no limit. It is a DIFFERENT sentence from [`QUEUE_REQUIRED_MESSAGE`], which
/// the historical endpoint beside it states for its own narrower rule, and the two are not
/// interchangeable.
pub const QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE: &str = "You must include at least one \
     Queue or Routing ProfileId when you include a Filter in your request.";

/// Connect's refusal for a real-time metric request whose filter names neither a queue nor a
/// routing profile: the modelled `InvalidParameterException` (HTTP 400) carrying
/// [`QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE`].
#[must_use]
pub fn queue_or_routing_profile_required() -> InvalidParameterException {
    InvalidParameterException {
        message: Some(QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE.to_string()),
    }
}

/// Connect's refusal for a real-time metric request whose filter names BOTH of the resource
/// dimensions that endpoint narrows metrics by: the modelled `InvalidParameterException`
/// (HTTP 400) carrying [`QUEUE_AND_ROUTING_PROFILE_EXCLUSIVE_MESSAGE`].
pub fn queue_and_routing_profile_exclusive() -> InvalidParameterException {
    InvalidParameterException {
        message: Some(QUEUE_AND_ROUTING_PROFILE_EXCLUSIVE_MESSAGE.to_string()),
    }
}

/// The `Message` Amazon Connect's REAL-TIME metric endpoint states for a `Filters` naming BOTH
/// resource dimensions it narrows metrics by.
///
/// Entirely fixed text, with no variable part: it names the two dimensions the request may not
/// combine and quotes nothing it carried — no queue, no routing profile and no count of either.
/// The rule is the one that member's own documentation states, read strictly: the report is
/// narrowed by "the queues or routing profiles", so ONE of the two is the dimension a report is
/// cut along and a request naming both asks for two.
pub const QUEUE_AND_ROUTING_PROFILE_EXCLUSIVE_MESSAGE: &str =
    "You cannot filter by both Queue and Routing Profile.";

/// How the real-time metric operation judges the resources its request's `Filters` names, or
/// `None` for a filter that names exactly one of them.
///
/// That endpoint narrows its metrics by ONE of two resource dimensions — "Metric data is
/// retrieved only for the resources associated with the queues or routing profiles, and by any
/// channels included in the filter"
/// (`smithy_query(query="doc",shape="GetCurrentMetricDataRequest",member="Filters")`) — so a
/// filter naming a routing profile and no queue is one it can narrow by, a filter naming NEITHER
/// has no dimension to narrow along, and a filter naming BOTH asks for two dimensions at once.
/// Each of those two is refused in the sentence this endpoint publishes for it, and the
/// combination is reported first, because a request naming both resources named one of them
/// (so the other rule has nothing to say about it). Lists of other kinds (channels, subtypes,
/// agent statuses) narrow a scope rather than name one, so none of them satisfies the rule on its
/// own and none of them makes a request name two dimensions.
#[must_use]
pub fn current_queue_filter_refusal(filters: &Filters) -> Option<InvalidParameterException> {
    let queues = names_anything(filters.queues.as_ref());
    let routing_profiles = names_anything(filters.routing_profiles.as_ref());
    if queues && routing_profiles {
        return Some(queue_and_routing_profile_exclusive());
    }
    (!queues && !routing_profiles).then(queue_or_routing_profile_required)
}

/// The modelled `@length` maximum of `com.amazonaws.connect#Queues` and of
/// `com.amazonaws.connect#RoutingProfiles`
/// (`smithy_query(query="shape",shape="Queues,RoutingProfiles")` -> length min 1 max 100 for
/// each), which both v1 metric endpoints publish in prose as well ("You should specify at least
/// one queue, and can specify up to 100 queues per request", "A list of up to 100 routing profile
/// IDs or ARNs"): how many of one kind of resource ONE metric request may narrow by.
pub const FILTER_RESOURCE_MAXIMUM: usize = 100;

/// The kind of resource Amazon Connect names a filter's queue list by, when it refuses one past
/// its maximum.
///
/// The resource behind the identifiers that list carries: its member targets `QueueId`
/// (`smithy_query(query="shape",shape="Queues")`), so the kind is that identifier shape without
/// the `Id` the identifier adds — the way the service names the resource rather than the member.
pub const QUEUE_RESOURCE_KIND: &str = "Queue";

/// The same naming for a filter's routing-profile list, whose member targets `RoutingProfileId`
/// (`smithy_query(query="shape",shape="RoutingProfiles")`).
pub const ROUTING_PROFILE_RESOURCE_KIND: &str = "RoutingProfile";

/// Connect's refusal for a metric request whose filter names more resources of one kind than that
/// filter admits: the modelled `InvalidParameterException` (HTTP 400) carrying
/// `Requesting resource <kind> number is more than maximum: <maximum>`.
///
/// Fixed text (`Requesting resource `, ` number is more than maximum: `) with two variable parts,
/// neither of them a value the caller sent: the KIND of resource whose list is over the limit —
/// which is the list the caller has to trim, and one of the kinds the filter's own members
/// publish ([`QUEUE_RESOURCE_KIND`], [`ROUTING_PROFILE_RESOURCE_KIND`]) — and that list's own
/// modelled maximum. Neither how many entries the request carried nor any of them is quoted back.
#[must_use]
pub fn resource_over_maximum(kind: &str, maximum: usize) -> InvalidParameterException {
    InvalidParameterException {
        message: Some(format!(
            "Requesting resource {kind} number is more than maximum: {maximum}"
        )),
    }
}

/// How a v1 metric operation judges how MANY resources of each kind its request's `Filters`
/// names, or `None` for a filter inside every maximum.
///
/// The two resource lists are judged in the order the filter declares them — the queue list, then
/// the routing-profile list — and each against its own modelled maximum, so a request over the
/// limit on one of them is told which kind of resource to trim. The rule is applied by the
/// handler rather than at the request boundary (`skip_validation` on `Filters` in
/// `crate::ops::types`): a body carrying one list too long is a body the service READ, so the
/// refusal states the limit it broke rather than reporting the whole document as unreadable.
///
/// Shared by both v1 endpoints, because the member they judge is the same shape: a filter one of
/// them refuses for its size is refused for its size by the other.
#[must_use]
pub fn filter_resource_refusal(filters: &Filters) -> Option<InvalidParameterException> {
    let over = |values: Option<&Vec<String>>| {
        values.is_some_and(|values| values.len() > FILTER_RESOURCE_MAXIMUM)
    };
    if over(filters.queues.as_ref()) {
        return Some(resource_over_maximum(
            QUEUE_RESOURCE_KIND,
            FILTER_RESOURCE_MAXIMUM,
        ));
    }
    over(filters.routing_profiles.as_ref()).then(|| {
        resource_over_maximum(ROUTING_PROFILE_RESOURCE_KIND, FILTER_RESOURCE_MAXIMUM)
    })
}

/// The channels a v1 metric report is retrieved for, which BOTH endpoints publish on their own
/// `Filters` member ("Channels: 3 (VOICE, CHAT, and TASK channels are supported.)",
/// "VOICE, CHAT, and TASK channels are supported"):
/// `smithy_query(query="doc",shape="GetCurrentMetricDataRequest,GetMetricDataRequest",member="Filters")`.
///
/// It is a SUBSET of the set the model's own enum admits
/// (`smithy_query(query="shape",shape="Channel")` -> VOICE, CHAT, TASK, EMAIL), which is why the
/// member's own `@length` maximum counts one channel more than the limit the doc publishes: a
/// channel the enum admits and these reports are not retrieved for is a value the request carried
/// readably and the endpoint cannot act on.
pub const SUPPORTED_CHANNELS: &[&str] = &["VOICE", "CHAT", "TASK"];

/// Connect's refusal for a metric request filtering by a channel these reports are not retrieved
/// for: the modelled `InvalidParameterException` (HTTP 400) carrying
/// `This channel <channel> is not supported yet`.
///
/// Fixed text (`This channel `, ` is not supported yet`) with one variable part — the channel the
/// request named, which is what the caller has to drop, and a member of the set the model's own
/// enum declares rather than arbitrary caller input (a value outside that set never reaches here:
/// the enum is what the request boundary reads the member against).
#[must_use]
pub fn channel_not_supported(channel: &str) -> InvalidParameterException {
    InvalidParameterException {
        message: Some(format!("This channel {channel} is not supported yet")),
    }
}

/// How a v1 metric operation judges the channels its request's `Filters` names, or `None` for a
/// filter naming only channels these reports are retrieved for.
///
/// The FIRST unsupported channel, in the order the request listed them, because the sentence names
/// one. Shared by both endpoints, which publish the same three channels.
#[must_use]
pub fn channel_filter_refusal(filters: &Filters) -> Option<InvalidParameterException> {
    filters
        .channels
        .as_ref()?
        .iter()
        .find(|channel| !SUPPORTED_CHANNELS.contains(&channel.as_str()))
        .map(|channel| channel_not_supported(channel))
}

/// How many queues a REAL-TIME metric request filtering by a routing step expression has to name:
/// "When using the `RoutingStepExpression` filter, you need to pass exactly one `QueueId`"
/// (`smithy_query(query="doc",shape="GetCurrentMetricDataRequest",member="Filters")`).
pub const ROUTING_STEP_EXPRESSION_QUEUES: usize = 1;

/// The `Message` that endpoint states for a request filtering by a routing step expression
/// without naming exactly that many queues.
///
/// Entirely fixed text, with no variable part: it names the filter whose rule was broken and the
/// member that has to accompany it, and quotes neither the expressions the request carried nor the
/// queues it named.
pub const ROUTING_STEP_EXPRESSION_QUEUE_MESSAGE: &str = "When filtering by Routing Step \
     Expression, you must also specify one and only one Queue filter.";

/// Connect's refusal for a real-time metric request whose routing-step-expression filter is not
/// accompanied by exactly one queue: the modelled `InvalidParameterException` (HTTP 400) carrying
/// [`ROUTING_STEP_EXPRESSION_QUEUE_MESSAGE`].
#[must_use]
pub fn routing_step_expression_queue_required() -> InvalidParameterException {
    InvalidParameterException {
        message: Some(ROUTING_STEP_EXPRESSION_QUEUE_MESSAGE.to_string()),
    }
}

/// How the real-time metric operation judges a filter naming routing step expressions, or `None`
/// for one naming none — the rule that member's own documentation publishes: a report narrowed by
/// a step of a routing criteria is narrowed within ONE queue, so such a filter has to name exactly
/// one.
#[must_use]
pub fn routing_step_expression_refusal(filters: &Filters) -> Option<InvalidParameterException> {
    if !names_anything(filters.routing_step_expressions.as_ref()) {
        return None;
    }
    let queues = filters.queues.as_ref().map_or(0, Vec::len);
    (queues != ROUTING_STEP_EXPRESSION_QUEUES).then(routing_step_expression_queue_required)
}

/// The filter lists a real-time metric request may only narrow by BESIDE a queue, each named as
/// the dimension it narrows — the spelling the model's own `Grouping` enum carries for it
/// (`smithy_query(query="shape",shape="Grouping")` -> QUEUE, CHANNEL, ROUTING_PROFILE,
/// ROUTING_STEP_EXPRESSION, AGENT_STATUS, SUBTYPE, VALIDATION_TEST_TYPE), because that is the
/// vocabulary the refusal below names a filter by rather than the member name the request carries
/// it under.
///
/// The rule is the one that endpoint's own `Filters` member publishes, once per list: "When using
/// `AgentStatuses` as filter make sure Queues is added as primary filter", and the same sentence
/// for `Subtypes` and for `ValidationTestTypes`
/// (`smithy_query(query="doc",shape="GetCurrentMetricDataRequest",member="Filters")`).
pub const QUEUE_PRIMARY_FILTER_KINDS: &[&str] = &["AGENT_STATUS", "SUBTYPE", "VALIDATION_TEST_TYPE"];

/// Connect's refusal for a metric request narrowing by one of those dimensions without naming the
/// queue it has to accompany: the modelled `InvalidParameterException` (HTTP 400) carrying
/// `<kind> filter can only be used with QUEUE filter`.
///
/// Fixed text (` filter can only be used with QUEUE filter`) with one variable part — the
/// dimension whose list the request carried, taken from [`QUEUE_PRIMARY_FILTER_KINDS`], which is
/// what the caller has to accompany or drop. Nothing the request carried is quoted back: not the
/// identifiers in that list, nor how many of them there were.
#[must_use]
pub fn filter_requires_queue(kind: &str) -> InvalidParameterException {
    InvalidParameterException {
        message: Some(format!(
            "{kind} filter can only be used with QUEUE filter"
        )),
    }
}

/// How the real-time metric operation judges a filter narrowing by one of the dimensions that
/// accompany a queue, or `None` for a filter that names a queue or names none of them.
///
/// The FIRST such list the filter carries, in the order the member declares them, because the
/// sentence names one dimension.
#[must_use]
pub fn primary_queue_filter_refusal(filters: &Filters) -> Option<InvalidParameterException> {
    if names_anything(filters.queues.as_ref()) {
        return None;
    }
    let carried = [
        filters.agent_statuses.as_ref(),
        filters.subtypes.as_ref(),
        filters.validation_test_types.as_ref(),
    ];
    carried
        .iter()
        .zip(QUEUE_PRIMARY_FILTER_KINDS)
        .find(|(values, _)| names_anything(**values))
        .map(|(_, kind)| filter_requires_queue(kind))
}

/// The dimension a real-time metric request may only aggregate BY beside a primary `QUEUE`
/// grouping, wherever in the list it sits, as its own `Groupings` member publishes it: "If you
/// group by `AGENT_STATUS`, you must include the `QUEUE` as the primary grouping and use queue
/// filter" (`smithy_query(query="doc",shape="GetCurrentMetricDataRequest",member="Groupings")`).
pub const QUEUE_PRIMARY_GROUPING: &str = "AGENT_STATUS";

/// The dimensions that same member publishes the rule for ONLY as a secondary grouping: "If you
/// group by `SUBTYPE` or `VALIDATION_TEST_TYPE` as secondary grouping then you must include
/// `QUEUE` as primary grouping and use Queue as filter".
///
/// So either of them as the PRIMARY grouping — the first item of the list — is a report this
/// endpoint aggregates, and only a list that puts one of them AFTER another dimension has to name
/// the queue first.
pub const SECONDARY_QUEUE_GROUPINGS: &[&str] = &["SUBTYPE", "VALIDATION_TEST_TYPE"];

/// The grouping a report is aggregated by FIRST, which that member publishes as the primary one:
/// "The grouping list is an ordered list, with the first item in the list defined as the primary
/// grouping."
pub const PRIMARY_GROUPING: &str = "QUEUE";

/// Connect's refusal for a metric request aggregating by one of those dimensions without the
/// primary queue grouping: the modelled `InvalidParameterException` (HTTP 400) carrying
/// `<grouping> grouping can only be used with QUEUE grouping`.
///
/// Fixed text (` grouping can only be used with QUEUE grouping`) with one variable part — the
/// dimension the request aggregated by. It is the grouping counterpart of
/// [`filter_requires_queue`], and the two sentences differ in the word they name the list by, so
/// neither is interchangeable with the other.
#[must_use]
pub fn grouping_requires_queue(grouping: &str) -> InvalidParameterException {
    InvalidParameterException {
        message: Some(format!(
            "{grouping} grouping can only be used with {PRIMARY_GROUPING} grouping"
        )),
    }
}

/// How the real-time metric operation judges a grouping list naming one of those dimensions, or
/// `None` for a list whose primary grouping is the queue, and for one naming none of them where
/// its own member asks for that queue.
///
/// The dimension whose rule holds wherever it sits ([`QUEUE_PRIMARY_GROUPING`]) is reported first,
/// then the first of the ones whose rule holds only in a SECONDARY position
/// ([`SECONDARY_QUEUE_GROUPINGS`], read past the primary one), in the order the request listed
/// them — because the sentence names one dimension.
#[must_use]
pub fn primary_queue_grouping_refusal(
    groupings: Option<&[String]>,
) -> Option<InvalidParameterException> {
    let groupings = groupings?;
    if groupings
        .first()
        .is_some_and(|primary| primary == PRIMARY_GROUPING)
    {
        return None;
    }
    if groupings
        .iter()
        .any(|grouping| grouping == QUEUE_PRIMARY_GROUPING)
    {
        return Some(grouping_requires_queue(QUEUE_PRIMARY_GROUPING));
    }
    groupings
        .iter()
        .skip(1)
        .find(|grouping| SECONDARY_QUEUE_GROUPINGS.contains(&grouping.as_str()))
        .map(|grouping| grouping_requires_queue(grouping))
}

/// The groupings the HISTORICAL metric endpoint does not aggregate by, which its own `Groupings`
/// member publishes: "RoutingStepExpression is not a valid filter for GetMetricData and we
/// recommend switching to GetMetricDataV2 for more up-to-date features"
/// (`smithy_query(query="doc",shape="GetMetricDataRequest",member="Groupings")`).
///
/// A value the model's own `Grouping` enum admits and that endpoint does not aggregate by is a
/// value the request carried readably and the endpoint cannot act on — the grouping counterpart of
/// [`SUPPORTED_CHANNELS`], stated as the set the endpoint publishes as unsupported because that is
/// the half its documentation names.
pub const UNSUPPORTED_HISTORICAL_GROUPINGS: &[&str] = &["ROUTING_STEP_EXPRESSION"];

/// Connect's refusal for a metric request aggregating by a dimension the endpoint does not report
/// by: the modelled `InvalidParameterException` (HTTP 400) carrying
/// `This grouping <grouping> is not supported yet`.
///
/// Fixed text (`This grouping `, ` is not supported yet`) with one variable part — the grouping the
/// request named, a member of the set the model's own enum declares (a value outside that set
/// never reaches here: it is the body this service could not read, [`groupings_refusal`]). It is
/// the same sentence shape the channel rule states ([`channel_not_supported`]), which is what that
/// plane says of a dimension it has not taken up yet.
#[must_use]
pub fn grouping_not_supported(grouping: &str) -> InvalidParameterException {
    InvalidParameterException {
        message: Some(format!("This grouping {grouping} is not supported yet")),
    }
}

/// How the historical metric operation judges the dimensions its request aggregates by, or `None`
/// for a list it reports by: the FIRST grouping that endpoint publishes as not valid for it, in
/// the order the request listed them.
#[must_use]
pub fn historical_grouping_refusal(
    groupings: Option<&[String]>,
) -> Option<InvalidParameterException> {
    groupings?
        .iter()
        .find(|grouping| UNSUPPORTED_HISTORICAL_GROUPINGS.contains(&grouping.as_str()))
        .map(|grouping| grouping_not_supported(grouping))
}

/// The modelled `@length` bounds of `com.amazonaws.connect#FiltersV2List`/// (`smithy_query(query="shape",shape="FiltersV2List")` -> length min 1 max 5), which the
/// `FilterKey` doc states in prose as well ("There must be at least 1 key and a maximum 5
/// keys").
pub const FILTERS_V2_MINIMUM: usize = 1;
/// See [`FILTERS_V2_MINIMUM`].
pub const FILTERS_V2_MAXIMUM: usize = 5;

/// Connect's refusal for a filter list that names one key twice: the modelled
/// `InvalidRequestException` (HTTP 400) carrying
/// `Invalid request with duplicate filter: <filterKey>`.
///
/// Fixed text plus one variable part — the repeated key, taken from the request, because WHICH
/// key was repeated is what the caller has to drop.
pub fn duplicate_filter(filter_key: &str) -> InvalidRequestException {
    InvalidRequestException {
        message: Some(format!("Invalid request with duplicate filter: {filter_key}")),
        reason: None,
    }
}

/// Connect's refusal for a filter list outside the bound its member declares: the modelled
/// `InvalidRequestException` (HTTP 400) carrying
/// `Request does not contain a valid list of filters`.
///
/// Entirely fixed text — it reports neither how many filters the request carried nor which of
/// them it read — so the list is named as the one thing the request got wrong and nothing the
/// caller sent is quoted back.
pub fn invalid_filter_list() -> InvalidRequestException {
    InvalidRequestException {
        message: Some(INVALID_FILTER_LIST_MESSAGE.to_string()),
        reason: None,
    }
}

/// See [`invalid_filter_list`].
pub const INVALID_FILTER_LIST_MESSAGE: &str = "Request does not contain a valid list of filters";

/// The first `FilterKey` `filters` carries more than once, in the order the request listed them,
/// or `None` when every key is distinct. A filter that names no key at all is not a key, so it
/// neither repeats nor is repeated.
#[must_use]
pub fn duplicate_filter_key(filters: &[FilterV2]) -> Option<&str> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    filters.iter().find_map(|filter| {
        let key = filter.filter_key.as_deref()?;
        (!seen.insert(key)).then_some(key)
    })
}

/// How a metric operation judges the filter list a request carries, or `None` for a list it can
/// filter by: the repeated key first, then the list's own modelled bound, so a caller that
/// repeated a key is told to de-duplicate rather than to shorten.
pub fn filters_refusal(filters: &[FilterV2]) -> Option<InvalidRequestException> {
    if let Some(repeated) = duplicate_filter_key(filters) {
        return Some(duplicate_filter(repeated));
    }
    (!(FILTERS_V2_MINIMUM..=FILTERS_V2_MAXIMUM).contains(&filters.len()))
        .then(invalid_filter_list)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text of a refusal, whichever of the two classes it is.
    fn sentence(refusal: Option<MetricRequestRefusal>) -> Option<String> {
        match refusal {
            Some(MetricRequestRefusal::Request(held)) => held.message,
            Some(MetricRequestRefusal::Parameter(held)) => held.message,
            None => None,
        }
    }

    /// A grouping list inside the bound is accepted, a longer one is the limit's own sentence,
    /// and a value the model's set does not carry is the body this service could not read.
    #[test]
    fn the_grouping_rule_spans_the_bound_and_the_value_set() {
        let valid: Vec<String> = GROUPING_VALUES
            .iter()
            .take(GROUPINGS_MAXIMUM)
            .map(|value| (*value).to_string())
            .collect();
        assert!(
            groupings_refusal(Some(&valid)).is_none(),
            "case a list at the bound: expected no refusal, got {:?}",
            groupings_refusal(Some(&valid))
        );
        assert!(
            groupings_refusal(None).is_none(),
            "case no grouping list: expected no refusal"
        );

        let mut over: Vec<String> = valid.clone();
        over.push(GROUPING_VALUES[GROUPINGS_MAXIMUM].to_string());
        let message = sentence(groupings_refusal(Some(&over)));
        assert_eq!(
            message.as_deref(),
            Some("You can specify a maximum of 2 groupings."),
            "case one past the bound: got {message:?}"
        );
        assert!(
            matches!(
                groupings_refusal(Some(&over)),
                Some(MetricRequestRefusal::Parameter(_))
            ),
            "case one past the bound: expected the parameter class"
        );

        let unknown = vec!["NOT_A_GROUPING".to_string()];
        let message = sentence(groupings_refusal(Some(&unknown)));
        assert_eq!(
            message.as_deref(),
            Some(super::super::INVALID_REQUEST_BODY_MESSAGE),
            "case a value the set does not carry: got {message:?}"
        );
        assert!(
            matches!(
                groupings_refusal(Some(&unknown)),
                Some(MetricRequestRefusal::Request(_))
            ),
            "case a value the set does not carry: expected the request class"
        );
    }

    /// The repeated key is the one the sentence names, and it is reported ahead of the list's
    /// own bound.
    #[test]
    fn the_filter_rule_names_the_repeated_key_before_the_bound() {
        let filter = |key: &str| FilterV2 {
            filter_key: Some(key.to_string()),
            ..FilterV2::default()
        };
        let distinct: Vec<FilterV2> = ["QUEUE", "CHANNEL"].iter().map(|key| filter(key)).collect();
        assert!(
            filters_refusal(&distinct).is_none(),
            "case distinct keys: expected no refusal"
        );

        // Past the bound AND repeating a key: the repetition is what is reported.
        let repeated: Vec<FilterV2> = [
            "QUEUE",
            "CHANNEL",
            "AGENT",
            "ROUTING_PROFILE",
            "QUEUE",
            "AGENT_HIERARCHY_LEVEL_ONE",
        ]
        .iter()
        .map(|key| filter(key))
        .collect();
        let message = filters_refusal(&repeated).and_then(|refusal| refusal.message);
        assert_eq!(
            message.as_deref(),
            Some("Invalid request with duplicate filter: QUEUE"),
            "case a repeated key past the bound: got {message:?}"
        );

        let too_many: Vec<FilterV2> = [
            "QUEUE",
            "CHANNEL",
            "AGENT",
            "ROUTING_PROFILE",
            "AGENT_HIERARCHY_LEVEL_ONE",
            "AGENT_HIERARCHY_LEVEL_TWO",
        ]
        .iter()
        .map(|key| filter(key))
        .collect();
        let message = filters_refusal(&too_many).and_then(|refusal| refusal.message);
        assert_eq!(
            message.as_deref(),
            Some(INVALID_FILTER_LIST_MESSAGE),
            "case distinct keys past the bound: got {message:?}"
        );

        let none: Vec<FilterV2> = Vec::new();
        let message = filters_refusal(&none).and_then(|refusal| refusal.message);
        assert_eq!(
            message.as_deref(),
            Some(INVALID_FILTER_LIST_MESSAGE),
            "case no filter at all: got {message:?}"
        );
    }

    /// The v2 endpoint's grouping limit is its own sentence, at its own larger bound.
    #[test]
    fn the_v2_grouping_limit_is_its_own_sentence() {
        let list = |count: usize| -> Vec<String> {
            (0..count).map(|slot| format!("GROUPING_{slot}")).collect()
        };
        for count in 0..=GROUPINGS_V2_MAXIMUM {
            let groupings = list(count);
            assert!(
                groupings_v2_refusal(Some(&groupings)).is_none(),
                "case {count} groupings: expected no refusal, got {:?}",
                groupings_v2_refusal(Some(&groupings))
            );
        }
        let over = list(GROUPINGS_V2_MAXIMUM + 1);
        let message = groupings_v2_refusal(Some(&over)).and_then(|refusal| refusal.message);
        assert_eq!(
            message.as_deref(),
            Some(TOO_MANY_GROUPINGS_V2_MESSAGE),
            "case one past the v2 bound: got {message:?}"
        );
        assert_ne!(
            TOO_MANY_GROUPINGS_V2_MESSAGE,
            too_many_groupings().message.unwrap_or_default(),
            "the two endpoints state different sentences for their own limits"
        );
    }

    /// Each v1 endpoint asks its filter for the resource dimensions IT narrows by, and refuses a
    /// filter it cannot narrow along in its own sentence: the real-time endpoint takes a queue or
    /// a routing profile but not both, the historical one takes the queue.
    #[test]
    fn each_endpoint_asks_its_filter_for_the_resources_it_narrows_by() {
        let list = |values: &[&str]| Some(values.iter().map(|value| (*value).to_string()).collect());
        // (case, the filter, the real-time endpoint's refusal, whether the historical one
        // refuses it). The rows span which resource list the filter names and what else it
        // carries.
        let rows: [(&str, Filters, Option<&str>, bool); 6] = [
            (
                "a filter naming nothing at all",
                Filters::default(),
                Some(QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE),
                true,
            ),
            (
                "a filter naming a queue",
                Filters {
                    queues: list(&["QUEUE-1"]),
                    ..Filters::default()
                },
                None,
                false,
            ),
            (
                "a filter naming a routing profile",
                Filters {
                    routing_profiles: list(&["PROFILE-1"]),
                    ..Filters::default()
                },
                None,
                true,
            ),
            (
                "a filter naming both",
                Filters {
                    queues: list(&["QUEUE-1"]),
                    routing_profiles: list(&["PROFILE-1"]),
                    ..Filters::default()
                },
                Some(QUEUE_AND_ROUTING_PROFILE_EXCLUSIVE_MESSAGE),
                false,
            ),
            (
                "a filter naming only a channel",
                Filters {
                    channels: list(&["CHAT"]),
                    ..Filters::default()
                },
                Some(QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE),
                true,
            ),
            (
                "a filter whose resource lists arrived empty",
                Filters {
                    queues: Some(Vec::new()),
                    routing_profiles: Some(Vec::new()),
                    ..Filters::default()
                },
                Some(QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE),
                true,
            ),
        ];

        for (case, filters, real_time_sentence, historical_refused) in rows {
            let real_time = current_queue_filter_refusal(&filters);
            assert_eq!(
                real_time
                    .as_ref()
                    .and_then(|refusal| refusal.message.as_deref()),
                real_time_sentence,
                "case {case:?} on the real-time endpoint: expected {real_time_sentence:?}, got \
                 {real_time:?}"
            );

            let historical = queue_filter_refusal(&filters);
            assert_eq!(
                historical.is_some(),
                historical_refused,
                "case {case:?} on the historical endpoint: expected \
                 refused={historical_refused}, got {historical:?}"
            );
            if historical_refused {
                let message = historical.and_then(|refusal| refusal.message);
                assert_eq!(
                    message.as_deref(),
                    Some(QUEUE_REQUIRED_MESSAGE),
                    "case {case:?} on the historical endpoint: got {message:?}"
                );
            }
        }

        assert_ne!(
            QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE, QUEUE_REQUIRED_MESSAGE,
            "the two endpoints state different sentences for their own filter rules"
        );
    }

    /// RULE: how many resources of one kind a metric filter may name is the maximum that list's
    /// own member declares, and a filter past it is refused by NAMING that kind of resource and
    /// that maximum — never how many the request carried, and never one of them.
    ///
    /// The rows span both resource lists the rule covers, both ends of each list's bound and one
    /// past it, and a filter whose OTHER lists are long enough to break the limit if the rule
    /// were read off the wrong member.
    #[test]
    fn each_resource_list_is_held_to_the_maximum_its_member_declares() {
        let ids = |count: usize| -> Option<Vec<String>> {
            Some((0..count).map(|slot| format!("resource-{slot}")).collect())
        };
        // (case, the filter, the sentence the endpoints state for it)
        let rows: [(&str, Filters, Option<&str>); 7] = [
            (
                "a filter naming one queue",
                Filters {
                    queues: ids(1),
                    ..Filters::default()
                },
                None,
            ),
            (
                "a filter naming as many queues as the maximum admits",
                Filters {
                    queues: ids(FILTER_RESOURCE_MAXIMUM),
                    ..Filters::default()
                },
                None,
            ),
            (
                "a filter naming one queue past the maximum",
                Filters {
                    queues: ids(FILTER_RESOURCE_MAXIMUM + 1),
                    ..Filters::default()
                },
                Some("Requesting resource Queue number is more than maximum: 100"),
            ),
            (
                "a filter naming as many routing profiles as the maximum admits",
                Filters {
                    routing_profiles: ids(FILTER_RESOURCE_MAXIMUM),
                    ..Filters::default()
                },
                None,
            ),
            (
                "a filter naming one routing profile past the maximum",
                Filters {
                    routing_profiles: ids(FILTER_RESOURCE_MAXIMUM + 1),
                    ..Filters::default()
                },
                Some("Requesting resource RoutingProfile number is more than maximum: 100"),
            ),
            (
                "a filter past the maximum on both lists, which names the queue list first",
                Filters {
                    queues: ids(FILTER_RESOURCE_MAXIMUM + 1),
                    routing_profiles: ids(FILTER_RESOURCE_MAXIMUM + 2),
                    ..Filters::default()
                },
                Some("Requesting resource Queue number is more than maximum: 100"),
            ),
            (
                "a filter whose other lists are longer than the resource maximum",
                Filters {
                    queues: ids(1),
                    agent_statuses: ids(FILTER_RESOURCE_MAXIMUM + 1),
                    subtypes: ids(FILTER_RESOURCE_MAXIMUM + 1),
                    ..Filters::default()
                },
                None,
            ),
        ];

        for (case, filters, sentence) in rows {
            let refusal = filter_resource_refusal(&filters);
            assert_eq!(
                refusal
                    .as_ref()
                    .and_then(|refusal| refusal.message.as_deref()),
                sentence,
                "case {case:?}: expected {sentence:?}, got {refusal:?}"
            );
            if let Some(stated) = refusal.and_then(|refusal| refusal.message) {
                assert!(
                    !stated.contains("resource-") && !stated.contains("101"),
                    "case {case:?}: the sentence quotes nothing the request carried, got \
                     {stated:?}"
                );
            }
        }
    }
}
