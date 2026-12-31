// SPDX-License-Identifier: CC0-1.0

//! The Lambda DATA SOURCES an alarm's `Metrics` array reads from: the `LAMBDA()` calls its
//! expressions make, answered BEFORE the evaluation pass that grades them.
//!
//! "Use the `Metrics` parameter to create an alarm based on a metric math expression"
//! (`PutMetricAlarmInput$Metrics`) — such an alarm is graded on the value of the query that
//! array returns, computed exactly as a `GetMetricData` request over the same array is answered
//! ([`State::resolved_query_array`]). An expression of that array may call a DATA SOURCE, whose
//! value is the series a Lambda connector answers for the window the evaluation grades
//! ([`crate::state::metric_data_source`]) — so an alarm watching one is graded on what that
//! connector returned and on nothing else.
//!
//! A connector is another service's function and an evaluation runs under this store's guard,
//! so the invocation cannot happen inside the pass: the calls the alarms the clock has made due
//! make are claimed under the guard ([`State::due_alarm_data_source_calls`]), invoked with it
//! RELEASED, and what each answered is recorded back into the store
//! ([`State::record_alarm_data_sources`]) for the pass that follows to grade — the same seam a
//! log alarm's scheduled query executions are made through
//! ([`crate::state::log_alarm_evaluation::scheduled_runs`]).
//!
//! The window a call is asked over is the one its alarm's evaluation grades
//! ([`State::evaluation_span`]), taken at the SAME instant the pass evaluates at, so the key a
//! call is answered under is the key the evaluation then looks it up by
//! ([`crate::state::metric_math::DataSourceCall::key`]). A call nothing answered leaves the
//! array unresolved and the alarm in the state it has, rather than graded without the series its
//! expression reads.

use ::smithy_server_runtime::EmbeddedEmulator;

use super::{graded_period, watched_query, EvaluationBudget, State};
use crate::ops::types::MetricAlarm;
use crate::state::metric_data_source::DataSourceOutcome;
use crate::state::metric_math::{DataSourceCall, MathSeries};

/// How many data-source calls ONE settle invokes a connector for.
///
/// A per-settle bound, not an AWS quota: every call is work on another service, and this store
/// may hold [`crate::state::MAX_ALARMS`] alarms whose arrays each make calls of their own, so
/// without it one request's fan-out would grow with everything the account has created. It sits
/// far above what a settled store asks of one request — an alarm is re-armed for
/// [`super::EVALUATION_DELAY_SECS`] once evaluated, so a settle pays only for the alarms that
/// came due in that span — and a call this bound stops is not answered wrongly: the alarm stays
/// due and the next settle makes it.
const MAX_CALLS_PER_SETTLE: usize = 16;

/// How many answers the store HOLDS between settles.
///
/// A capacity bound: the answers live in this process's memory and each is keyed by the window
/// it was asked over, so an answer a later evaluation cannot read is dead weight. Reaching the
/// bound drops what is held — the next settle answers the calls its own pass needs again — which
/// keeps what one store carries finite however long it runs.
const MAX_HELD_ANSWERS: usize = 64;

/// How long ONE SETTLE spends asking the connectors of its due alarms.
///
/// The same ceiling a log alarm's scheduled query executions share
/// ([`crate::state::log_alarm_evaluation::scheduled_runs`]) and for the same reason: a settle that
/// owes several calls cannot add up to a wait a caller notices, and what it does not reach stays
/// due for the next one.
const MAX_PASS_WAIT: ::std::time::Duration = ::std::time::Duration::from_secs(10);

/// How many data points ONE answer may carry and still be held for an evaluation to grade: the
/// same ceiling a resolution of a query array may retrieve in all
/// ([`crate::state::metric_query::MAX_RETRIEVED_POINTS`]), so an answer this store holds is one
/// an array could be resolved from.
const MAX_HELD_POINTS: usize = crate::state::metric_query::MAX_RETRIEVED_POINTS;

/// One data-source call an alarm this store holds needs answered: the call, the window and
/// granularity it is asked over, where it is addressed, and the key its answer is recorded
/// under.
#[derive(Debug, Clone)]
pub struct DueDataSourceCall {
    /// The key the answer is recorded under, which is what the evaluation looks it up by
    /// ([`DataSourceCall::key`]).
    pub key: String,
    /// The call itself: the connector it names and the arguments it passes.
    pub call: DataSourceCall,
    /// The range the connector is asked over, as `(start, end)` in epoch seconds.
    pub window: (f64, f64),
    /// The granularity it is asked at, in seconds.
    pub period: f64,
    /// The Region the invocation is addressed in: the one the alarm lives in.
    pub region: String,
    /// The alarm whose array makes the call, for the log record of a connector that failed.
    pub alarm_name: String,
}

/// Answer every data-source call the alarms this store has made due at `now_secs` make, and
/// record what each connector returned for the evaluation pass that follows.
///
/// `now_secs` is the instant the SETTLE is running at, the same one the pass evaluates at: the
/// window a call is asked over is read from it, so the two agree about which window the alarm is
/// being graded over.
pub async fn settle_alarm_data_sources<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &EmbeddedEmulator,
    now_secs: f64,
) {
    let Some(state) = crate::state::service_state(engine) else {
        // No store to evaluate. The handler that called this answers the store's absence with
        // its own modelled server fault; there is nothing to report from here.
        return;
    };
    let due = crate::service::off_the_async_worker(|| {
        // The claim is a CPU-bound fold under the store's lock, so it is moved off the async
        // worker exactly as the evaluation pass of the same settle is
        // ([`crate::state::alarm_actions`]): the runtime keeps serving every other request
        // while it runs, and what its budget does not reach stays due for the next settle.
        state.lock().due_alarm_data_source_calls(now_secs)
    });
    if due.is_empty() {
        return;
    }
    // ONE deadline for the WHOLE pass, so the wait a caller's settle inherits is bounded by it
    // however many calls that pass owes: each invocation is bounded by the integration's own
    // limit, and the calls this pass does not reach are made by the next settle.
    let deadline = ::std::time::Instant::now() + MAX_PASS_WAIT;
    let mut answered: Vec<(String, Vec<MathSeries>)> = Vec::with_capacity(due.len());
    for call in &due {
        if ::std::time::Instant::now() >= deadline {
            ::tracing::warn!(
                left = due.len() - answered.len(),
                "this settle reached its own limit before every alarm data source was asked, so \
                 the rest are asked by the next one"
            );
            break;
        }
        let outcome = crate::state::metric_data_source::answer(
            callback,
            &call.region,
            &call.call,
            call.window,
            call.period,
        )
        .await;
        match outcome {
            // What the connector ANSWERED is what the alarm grades, whether that is a series or
            // no series at all: a source that reported a failure of its own served no
            // datapoints, so the alarm is graded on none rather than on values nothing produced.
            // An answer carrying more datapoints than one resolution may hold is not held at all
            // ([`MAX_HELD_POINTS`]): the array it belongs to could not be resolved from it
            // anyway, so the alarm keeps the state it has.
            DataSourceOutcome::Answered(answer) => {
                let points: usize = answer.series.iter().map(|one| one.points.len()).sum();
                if points > MAX_HELD_POINTS {
                    ::tracing::warn!(
                        alarm = %call.alarm_name,
                        function = %call.call.function,
                        points,
                        "this alarm's data-source connector answered more data points than one \
                         resolution may hold, so its array is not resolved from it"
                    );
                } else {
                    answered.push((call.key.clone(), answer.series));
                }
            }
            // A connector that REFUSED the read answered nothing about the window: nothing is
            // recorded, so the array stays unresolved and the alarm keeps the state it has.
            DataSourceOutcome::Refused(message) => {
                ::tracing::warn!(
                    alarm = %call.alarm_name,
                    function = %call.call.function,
                    refusal = %message,
                    "this alarm's data-source connector refused the read, so its array is not \
                     resolved from it"
                );
            }
        }
    }
    state.lock().record_alarm_data_sources(answered);
}

/// One data-source call of an alarm's array with the window and granularity its evaluation
/// resolves that array over: the call, `(start, end)` in epoch seconds, and the period.
type CallOverAWindow = (DataSourceCall, (f64, f64), f64);

impl State {
    /// Every data-source call the alarms this store has made due at `now_secs` make, bounded by
    /// [`MAX_CALLS_PER_SETTLE`] and by what one request may spend on a pass over its alarms
    /// ([`EvaluationBudget`]).
    ///
    /// Only the alarms the clock has ALREADY made due are asked for: an alarm that is not due is
    /// not graded by the pass that follows, so nothing would read what its connector answered —
    /// and a read of this store never invokes anything on its own account.
    ///
    /// The walk is charged to the SAME budget the evaluation pass beside it is charged to, alarm
    /// by alarm and before each alarm's array is read: reading one array parses up to
    /// [`crate::state::metric_query::MAX_RESOLVED_QUERIES`] caller-written expressions and folds
    /// the series the alarm watches, so what one settle pays here is bounded by the budget's own
    /// alarm count, datapoints and wall clock rather than by how many alarms the account has
    /// created. An alarm the budget does not reach stays DUE and is claimed by the next settle,
    /// exactly as an evaluation the same budget stops is.
    #[must_use]
    pub fn due_alarm_data_source_calls(&self, now_secs: f64) -> Vec<DueDataSourceCall> {
        let mut due: Vec<DueDataSourceCall> = Vec::new();
        // The windows are read off each alarm's own configuration and the series it watches,
        // which is a fold over those series — charged to a budget of its own, as every fold of
        // this module is. The pass is owed its first alarm whatever the clock has already taken
        // ([`EvaluationBudget::start_pass`]), so a settle under load still claims one.
        let mut budget = EvaluationBudget::for_one_request();
        budget.start_pass();
        for (name, stored) in &self.alarms {
            if due.len() >= MAX_CALLS_PER_SETTLE || budget.spent() {
                break;
            }
            if now_secs < stored.evaluation_due_secs {
                continue;
            }
            let alarm = &stored.alarm;
            // Charged BEFORE the array is read, as every other walk over this store's alarms
            // charges the alarm it is about to visit.
            budget.charge_alarm();
            let calls = self.alarm_data_source_calls(alarm, now_secs, &mut budget);
            budget.settled_one();
            let Some(calls) = calls else {
                continue;
            };
            for (call, window, period) in calls {
                due.push(DueDataSourceCall {
                    key: call.key(window, period),
                    call,
                    window,
                    period,
                    region: alarm
                        .alarm_arn
                        .as_deref()
                        .and_then(::service_common::arn::parse)
                        .map(|arn| arn.region.to_string())
                        .unwrap_or_default(),
                    alarm_name: name.clone(),
                });
            }
        }
        due
    }

    /// The data-source calls ONE alarm's `Metrics` array makes, each with the window and
    /// granularity its evaluation would resolve the array over; `None` for an alarm that is not
    /// graded on such an array at all.
    fn alarm_data_source_calls(
        &self,
        alarm: &MetricAlarm,
        now_secs: f64,
        budget: &mut EvaluationBudget,
    ) -> Option<Vec<CallOverAWindow>> {
        let queries = alarm.metrics.as_deref()?;
        let parsed = crate::state::metric_query::parse_queries(queries).ok()?;
        let mut found: Vec<DataSourceCall> = Vec::new();
        for tree in parsed.values() {
            found.extend(crate::state::metric_math::data_source_calls(tree).ok()?);
        }
        if found.is_empty() {
            return None;
        }
        let (window, period) = self.alarm_resolution_window(alarm, now_secs, budget)?;
        Some(
            found
                .into_iter()
                .map(|call| (call, window, period))
                .collect(),
        )
    }

    /// The range and granularity ONE alarm's `Metrics` array is resolved over at `now_secs`: the
    /// windows its evaluation grades, laid on the alarm's own grid, exactly as the resolution
    /// that grades it lays them ([`State::resolved_query_array`]).
    fn alarm_resolution_window(
        &self,
        alarm: &MetricAlarm,
        now_secs: f64,
        budget: &mut EvaluationBudget,
    ) -> Option<((f64, f64), f64)> {
        let queries = alarm.metrics.as_deref()?;
        let graded = watched_query(queries, alarm.threshold_metric_id.as_deref())?;
        let span = self.evaluation_span(alarm, now_secs, budget)?;
        let period = graded_period(queries, graded);
        let start = span
            .grid
            .window_start(now_secs, span.range_periods.saturating_sub(1), period);
        let end = span.grid.range_end(now_secs, period);
        Some(((start, end), period))
    }

    /// Keep what the data-source calls of this store's due alarms answered, for the evaluation
    /// pass that grades them.
    ///
    /// REPLACES what an earlier settle recorded for the same call, and drops what it holds once
    /// it is carrying more than [`MAX_HELD_ANSWERS`]: an answer is keyed by the window it was
    /// asked over, so only an evaluation grading THAT window can read it, and one about a window
    /// no evaluation grades any more is dropped rather than held for the life of the process.
    pub fn record_alarm_data_sources(&mut self, answered: Vec<(String, Vec<MathSeries>)>) {
        if self.alarm_data_sources.len() > MAX_HELD_ANSWERS {
            self.alarm_data_sources.clear();
        }
        self.alarm_data_sources.extend(answered);
    }

    /// What the data-source call `key` answered, for the resolution of an alarm's array to
    /// compute over; `None` for a call nothing has answered.
    pub(super) fn alarm_data_source_series(&self, key: &str) -> Option<Vec<MathSeries>> {
        self.alarm_data_sources.get(key).cloned()
    }
}
