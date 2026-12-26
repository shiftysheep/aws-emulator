// SPDX-License-Identifier: CC0-1.0

//! A state's own error handling, as the walk applies it: the `Retry` that makes its next
//! attempt and the `Catch` that takes its failure over.
//!
//! One concern of the interpreter, held in one file. Which retrier or catcher ANSWERS for a
//! failure is read off the state's own members by the one reading of those rules this
//! service has ([`super::super::retriers`]); what lives here is what the walk DOES with
//! that answer — the attempts it makes, the interval it suspends the execution for before
//! each of them, and the branch a catcher sends the execution on at.

use super::*;

impl Interpreter<'_> {
    /// Run `work`, re-running it while one of the state's `Retry` retriers matches
    /// what it failed with and has attempts left.
    ///
    /// The retriers are scanned in the order the array declares them and the first one
    /// that names the failure decides, by the name the failure is reported under or by any
    /// other name it answers to ([`Failure::also_answers`]) — the one matching every
    /// `Catch` catcher is asked ([`Interpreter::catch_or_fail`]), so neither half of a
    /// state's error handling answers for a failure the other would not.
    ///
    /// The work is really RE-RUN, and the interval each retrier declares really
    /// lengthens the run, so a definition that retries reports an outcome that came
    /// due later than one that does not. The attempt the work is on is what the
    /// retried state reads through `$$.State.RetryCount`.
    ///
    /// The attempt after an interval happens at the END of it: for the state whose attempt
    /// is ONE unit of work — a `Task` state — a walk that may SUSPEND stops there and the
    /// clock makes that attempt ([`Interpreter::with_retries_parking`]), so the work of it
    /// observes the world as the interval left it. The states whose attempt is a whole
    /// nested machine (`Map`, `Parallel`) keep the interval on the walk's own clock: their
    /// retry closes and re-opens records only this walk holds — the Map Run an attempt
    /// belongs to, the branches a failure stopped — so their attempts are made here.
    pub(crate) fn with_retries(
        &mut self,
        state: &Map<String, Value>,
        at: Duration,
        work: &mut dyn FnMut(&mut Self, Duration) -> Attempt,
    ) -> Attempt {
        let enclosing = self.retry_count;
        let answer = self.retry_loop(None, state, at, work);
        self.retry_count = enclosing;
        answer
    }

    /// [`Interpreter::with_retries`] for the state `name`, whose next attempt the CLOCK may
    /// make: the interval a retrier declares SUSPENDS the walk at that state, which is then
    /// re-entered with `raw` — the input it was entered with — when the interval runs out
    /// ([`Interpreter::park_at_retry`]).
    pub(crate) fn with_retries_parking(
        &mut self,
        name: &str,
        raw: &Value,
        state: &Map<String, Value>,
        at: Duration,
        work: &mut dyn FnMut(&mut Self, Duration) -> Attempt,
    ) -> Attempt {
        let enclosing = self.retry_count;
        let answer = self.retry_loop(Some((name, raw)), state, at, work);
        self.retry_count = enclosing;
        answer
    }

    /// [`Interpreter::with_retries`]' loop, which leaves the attempt count for its
    /// caller to restore.
    ///
    /// `retried_state` is the state the loop may SUSPEND at, with the input it was entered
    /// with, for a caller whose attempt the clock may make; `None` for one that waits every
    /// interval out on its own clock.
    pub(super) fn retry_loop(
        &mut self,
        retried_state: Option<(&str, &Value)>,
        state: &Map<String, Value>,
        at: Duration,
        work: &mut dyn FnMut(&mut Self, Duration) -> Attempt,
    ) -> Attempt {
        let mut at = at;
        let mut attempts: Vec<u64> = state
            .get("Retry")
            .and_then(Value::as_array)
            .map(|retriers| vec![0; retriers.len()])
            .unwrap_or_default();
        // A walk CONTINUING from an answer to a task this state SUSPENDED at takes up
        // the retrier budget that task carried: the budget a `Retry` gives is the
        // STATE's, so `MaxAttempts` counts every attempt the execution has made at it
        // rather than restarting at each answer — which is what makes such a state
        // fail once its retriers are spent instead of retrying for ever. Set by
        // [`Interpreter::task_state`] for exactly the state the answer resumes — and by
        // the entry the CLOCK made for a state whose own retry interval has run out, whose
        // budget travels with that suspension ([`super::ParkedWait::retries_taken`]).
        if let Some(spent) = self.resumed_attempts.take().or_else(|| {
            retried_state.and_then(|(name, _)| self.resumed_retry_budget(name))
        }) {
            for (slot, taken) in attempts.iter_mut().zip(spent) {
                *slot = taken;
            }
        }
        // `$$.State.RetryCount` is how many attempts this state has already made,
        // which for a resumed one is what those retriers have spent between them.
        self.retry_count = attempts.iter().copied().fold(0, u64::saturating_add);
        loop {
            // What the state has spent so far, for a task this attempt may SUSPEND at:
            // the record it leaves carries it, so the answer's own walk can seed this
            // loop from it.
            self.attempts_spent = attempts.clone();
            let (outcome, end) = work(self, at);
            at = end;
            let Err(failure) = outcome else {
                return (outcome, at);
            };
            let Some(retriers) = state.get("Retry").and_then(Value::as_array) else {
                return (Err(failure), at);
            };
            // A failure that is the RUN's own condition rather than this state's work is
            // not re-attempted: the identity the work would be performed as was decided
            // once for the whole walk, so every further attempt is refused by that same
            // decision — the retrier's waits would be spent on an outcome nothing can
            // change ([`super::super::integration::Tasks::unassumable_identity`]).
            if self.refused_the_runs_identity(&failure) {
                return (Err(failure), at);
            }
            let mut retried = false;
            let reached = at;
            let mut waited = Duration::ZERO;
            for (index, retrier) in retriers.iter().enumerate() {
                let Some(retrier) = retrier.as_object() else {
                    continue;
                };
                if !failure.matched_by(retrier) {
                    continue;
                }
                let max_attempts = retrier
                    .get("MaxAttempts")
                    .and_then(Value::as_u64)
                    .unwrap_or(DEFAULT_RETRY_MAX_ATTEMPTS);
                let taken = attempts.get(index).copied().unwrap_or(0);
                if taken >= max_attempts {
                    break;
                }
                // The delay is already clamped finite and inside
                // [`MAX_WAIT_SECONDS`] by [`retry_delay_seconds`], whatever a
                // definition writes in `IntervalSeconds`, `BackoffRate`,
                // `MaxDelaySeconds` and `JitterStrategy`. The conversion and the
                // accumulation are
                // nevertheless written so NEITHER can panic: a caller-sized figure
                // must not be able to take the process down, so a delay that somehow
                // left that range waits no time at all and the offset saturates
                // rather than overflowing.
                let delay = Duration::try_from_secs_f64(retry_delay_seconds(retrier, taken))
                    .unwrap_or(Duration::ZERO);
                at = at.saturating_add(delay);
                waited = delay;
                if let Some(slot) = attempts.get_mut(index) {
                    *slot = taken + 1;
                }
                retried = true;
                break;
            }
            if !retried {
                return (Err(failure), at);
            }
            // A retry re-runs the work, and the attempt it re-runs records the events
            // of that attempt: a definition cannot ask for more attempts than the
            // execution's history carries, and a state whose retriers reach that quota
            // ends on the quota's own failure — the same one the next transition would
            // report — rather than on the attempt's. The attempt is charged HERE, and
            // not only where it records something, because an attempt may fail before
            // it reaches an event of its own — a `Map` state whose item source could not
            // be read reaches none — and this loop makes progress towards its end on
            // every iteration whatever the attempt did, however many attempts the
            // retrier declares.
            if self.events_left == 0 {
                return (Err(history_limit_exceeded()), at);
            }
            self.events_left -= 1;
            self.retry_count += 1;
            // "IntervalSeconds — the number of seconds before the first retry attempt":
            // the attempt this turn would make is due at the END of the interval the
            // retrier declared, so a walk that may suspend stops at the state and the
            // CLOCK makes that attempt ([`Interpreter::park_at_retry`]). What the attempt
            // does is then done at that instant: its work observes the world as the
            // interval left it, which is what lets a definition that polls by retrying get
            // through at all. A walk that cannot suspend — a synchronous run, a `Map`
            // iteration — makes the attempt here, with the interval on its own clock as
            // before.
            if let Some((name, raw)) = retried_state {
                if let Some(parked) =
                    self.park_at_retry(name, raw, reached, waited, &attempts)
                {
                    self.parked_wait = Some(parked);
                    return (Ok(raw.clone()), at);
                }
            }
        }
    }

    /// Whether `failure` is this walk's own IDENTITY being refused rather than an outcome
    /// of the state's work ([`super::super::integration::Tasks::unassumable_identity`]).
    ///
    /// Compared against the refusal the walk was handed, which is the one object that
    /// condition is worded in: a task's work that failed with the same error name says
    /// something else, and is retried exactly as before.
    pub(super) fn refused_the_runs_identity(&self, failure: &Failure) -> bool {
        let Some(refused) = self.tasks.unassumable_identity() else {
            return false;
        };
        failure.error.as_deref() == Some(refused.error.as_str())
            && failure.cause.as_deref() == Some(refused.cause.as_str())
    }

    /// The state the first matching `Catch` catcher names, or the failure itself when
    /// none does.
    ///
    /// `left` is the event the state records when a catcher takes over, so a caught
    /// state's history pairs the event it was entered with.
    ///
    /// The catchers are scanned in the order the array declares them and the FIRST one
    /// that names the failure takes it over — by the name the failure is reported under
    /// or by any other name it answers to ([`Failure::also_answers`], which is how a
    /// closure the language gives two names reaches a catcher naming either), never by
    /// how specifically a catcher names it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn catch_or_fail(
        &mut self,
        caught: (&str, &'static str),
        state: &Map<String, Value>,
        language: &'static str,
        raw: &Value,
        effective: &Value,
        failure: Failure,
        context: &Value,
        at: Duration,
    ) -> Result<StateStep, Fault> {
        let (name, left) = caught;
        // The failure as THIS state reports it: the quota sentence raised with no
        // producer named is the document this state produced, and a diagnosis this
        // service worded about one of the state's own expressions names that state and
        // the event it was entered at, so the error output a catcher is handed carries
        // the same cause the execution's own would ([`produced_by_state`],
        // [`names_its_state`]).
        let failure = reported_by_state(name, self.entered_at, failure);
        let catchers = state
            .get("Catch")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        for catcher in catchers {
            let Some(catcher) = catcher.as_object() else {
                continue;
            };
            if !failure.matched_by(catcher) {
                continue;
            }
            let Some(next) = catcher.get("Next").and_then(Value::as_str) else {
                return Err(
                    runtime("a 'Catch' catcher must carry a string 'Next'".to_string()).at(at),
                );
            };
            // "When a state reports an error and it matches a catcher, the state's
            // output is the error output", placed through the catcher's own
            // `ResultPath` — or, in JSONata, through the catcher's own `Output` and
            // `Assign`, which are the two places `$states.errorOutput` is in scope.
            // The catcher's `Assign` is evaluated the same way in the other language:
            // over the ERROR OUTPUT the catcher was handed, since that is the document
            // its own members read.
            let error_output = failure.payload();
            // The failure this state's own expressions raised is recorded where it
            // happened, whether or not this catcher answers for it: the state's own turn
            // is what knows where that event belongs among its events, so the fault is
            // left for it ([`Interpreter::caught_fault`]).
            self.caught_fault = Some(Box::new(failure.clone().at(at)));
            let value = match language {
                JSONATA => self
                    .jsonata_output(catcher, effective, None, Some(&error_output), context)
                    .map_err(|failure| failure.at(at))?,
                _ => {
                    self.jsonpath_assign(catcher, &error_output, context)
                        .map_err(|failure| failure.at(at))?;
                    self.place_result(catcher, raw, error_output, context, true)
                        .map_err(|failure| failure.at(at))?
                }
            };
            self.push_exited(left, name, at, &value);
            return Ok(StateStep {
                value,
                at,
                next: Next::Named(next.to_string()),
            });
        }
        Err(failure.at(at))
    }
}
