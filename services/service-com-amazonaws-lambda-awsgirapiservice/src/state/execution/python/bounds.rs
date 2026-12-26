// SPDX-License-Identifier: CC0-1.0

//! What ONE run of a `python3.x` handler may spend, and the host code that spends it.
//!
//! The bounds every phase of a run is held to live here: the deadline the phase it is in must
//! be over by, the traced events it has left, the memory it may hold, the ephemeral storage it
//! may be granted out of this process's pool, and how long one call, one wait or one nested
//! invocation of the guest may be held for. The interpreter's trace hook spends them
//! ([`Bounds::step`]), the host takes every baseline, and no guest-reachable call can read,
//! re-take or lift any of them — which is the containment the parent module describes.
//!
//! The parent ([`super`]) builds the interpreter these bounds are installed on and hands the
//! run over to it; what is here is only the accounting.

use super::*;

/// The run's budget, as the hook spends it. Shared with the host functions and read by the
/// caller after the run.
#[derive(Debug)]
pub struct Bounds {
    /// When the PHASE the run is in must be over: the initialization of the execution
    /// environment until [`Self::start`], and the handler's own run from there.
    pub(super) deadline: Mutex<Instant>,
    /// How long the handler may run for.
    pub(super) wall_clock: Duration,
    /// The clock every deadline of this run is read against, which the HOST hands the run
    /// ([`run_against`]) and no guest code can reach.
    pub(super) clock: Clock,
    /// When the HANDLER's run must be over, in milliseconds since the epoch, which is what
    /// the handler is told it has left. Set by [`Self::start`].
    pub(super) deadline_epoch_ms: ::std::sync::atomic::AtomicI64,
    /// How many traced events are left.
    pub(super) steps: AtomicU64,
    /// How much memory the run may add to this process.
    pub(super) memory_bytes: u64,
    /// How large the function's EPHEMERAL STORAGE is, in bytes: the most of what this run has
    /// faulted in that can be the `/tmp` it wrote rather than its own memory
    /// ([`Self::wrote_to_ephemeral_storage`]).
    pub(super) ephemeral_bytes: u64,
    /// How much of that this run has been GRANTED out of the process's own pool
    /// ([`EPHEMERAL_POOL`]), which is what the memory reading leaves out and what this run
    /// gives back when its bounds are dropped.
    pub(super) ephemeral_granted: AtomicU64,
    /// How large the handler's response may be.
    pub(super) response_bytes: usize,
    /// What this run holds of the host, measured from the instant the HOST marked as the
    /// run's own ([`Self::measure_memory_from_here`]) — which is what the run's own ceiling
    /// is judged on and what the run is reported to have used
    /// ([`Self::max_memory_bytes`]). Only the host marks that instant, so no guest can raise
    /// the baseline it is judged against.
    pub(super) held: Held,
    /// What this run has spent of the PROCESSOR since the host marked the start of the
    /// handler's own phase, as the run's own thread published it ([`Processor`]) — the reading
    /// its own span charges its WORK by, because the wall clock of a run also passes while
    /// every other run of this process is the one being scheduled. Only the run's own thread
    /// takes a reading, so no guest and no other run can raise the figure it is judged by.
    pub(super) processor: Processor,
    /// Which bound was breached, once one was. Latched: the answer to a run that spent its
    /// budget is that stop, whatever the guest does afterwards.
    pub(super) stopped: Mutex<Option<Stop>>,
    /// Whether a bound was breached at all, read without taking the lock.
    pub(super) breached: AtomicBool,
    /// Whether the INVOKE phase has begun ([`Self::start`]), which is when the handler's
    /// own deadline starts running.
    pub(super) spending: AtomicBool,
    /// How much of the span the handler's own WAITS asked for this host did not really wait
    /// out ([`Self::wait`]), in nanoseconds. A wait is charged to the function's `Timeout` in
    /// full, and this is the part of it no host time passed over.
    pub(super) waived_waiting: AtomicU64,
    /// How much of [`super::super::GUEST_WAIT_HOST_SPAN`] the waits of this run have really spent,
    /// in nanoseconds.
    pub(super) host_waiting: AtomicU64,
    /// How much of this host's own time the waits the HANDLER asked for have really spent, in
    /// nanoseconds — the part of [`Self::host_waiting`] taken inside the invoke phase.
    ///
    /// A wait is the handler's OWN time and is charged to the function's `Timeout` in full,
    /// while the rest of the host time the phase takes is this emulator interpreting the
    /// handler and is charged only past the span that is allowed ([`Self::spent_at`]), so the
    /// two are counted apart. The waits of the INIT phase are not the handler's and are
    /// counted on their own ([`Self::init_waiting`]).
    pub(super) invoke_waiting: AtomicU64,
    /// How long this run has sat SUSPENDED on a callback of the durable execution it is the
    /// run of ([`Self::suspend`]), in nanoseconds — a span charged to neither the function's
    /// `Timeout` nor this host's ceiling on one run, and bounded by
    /// [`super::super::CALLBACK_SUSPENSION_CEILING`].
    pub(super) suspended: AtomicU64,
    /// How long this run has sat BLOCKED on an invocation of a Lambda function it made and
    /// waited for ([`Self::opening_a_nested_invocation`]), in nanoseconds — a span charged to
    /// the function's `Timeout`, as AWS charges a caller for the invocation it waits on, and
    /// to this host's ceiling on one run NOT AT ALL, because what spends that host time is the
    /// invoked run, under its own ceiling.
    pub(super) nested_invocations: AtomicU64,
    /// How much of [`super::super::INIT_PHASE_LIMIT`] the code OUTSIDE the handler has asked to wait
    /// for, in nanoseconds — the waits taken before the invoke phase began
    /// ([`Self::start`]).
    ///
    /// The INIT phase has a span of its own, which the function's `Timeout` does not bound, so
    /// what an initialization spends is counted here and judged against that span
    /// ([`Self::past_the_init_limit`]).
    pub(super) init_waiting: AtomicU64,
    /// WHICH run this is, as an identity nothing else of this process shares: the runs of one
    /// process are NUMBERED ([`NEXT_RUN`]).
    ///
    /// A host reading held for the length of one run is held under this number rather than under
    /// the address of these bounds, because an address a dropped run held is an address the next
    /// run may be given — and the budget one run's threads have spent
    /// ([`super::super::guest_thread`]) must not be read as another run's.
    pub(super) run: u64,
}

/// The number the NEXT run of this process is given ([`Bounds::run`]). It starts at one, so zero
/// is the number of no run at all.
pub(super) static NEXT_RUN: AtomicU64 = AtomicU64::new(1);

impl Bounds {
    /// The bounds of a run with `budget`, in its INIT phase: the deadline is the one the
    /// initialization of the execution environment has, which is not the function's
    /// `Timeout` — the phase has a limit of its own ([`super::super::INIT_PHASE_LIMIT`]), and AWS
    /// retries an initialization that outlasts it under the configured function timeout, so
    /// what an initialization is given up on after is the two spans together. The handler's
    /// own deadline is taken by [`Self::start`], when the invoke phase begins.
    ///
    /// A run for which this emulator still has to BUILD an execution environment says so
    /// ([`Self::begin_provisioning`]) and has the initialization's own deadline read from the
    /// instant that environment is standing ([`Self::begin_initialization`]): the span this
    /// process spends on its own interpreter is a span of neither phase of the run.
    ///
    /// The MEMORY baselines are taken by [`Self::measure_memory_from_here`], once the
    /// interpreter this emulator builds is standing and before any of the run's own code is
    /// read — by the host, because a baseline a guest could re-take is no ceiling at all.
    pub(super) fn new(budget: &Budget, clock: Clock) -> Self {
        Self {
            deadline: Mutex::new(
                clock.now()
                    + super::super::INIT_PHASE_HOST_SPAN
                        .saturating_add(clock.host_span(budget.wall_clock)),
            ),
            wall_clock: budget.wall_clock,
            clock,
            deadline_epoch_ms: ::std::sync::atomic::AtomicI64::new(0),
            steps: AtomicU64::new(budget.steps),
            memory_bytes: budget.memory_bytes,
            ephemeral_bytes: budget
                .ephemeral_bytes
                .min(super::super::MAX_EPHEMERAL_HELD_BYTES),
            ephemeral_granted: AtomicU64::new(0),
            response_bytes: budget.response_bytes,
            held: Held::new(),
            processor: Processor::new(),
            stopped: Mutex::new(None),
            breached: AtomicBool::new(false),
            spending: AtomicBool::new(false),
            waived_waiting: AtomicU64::new(0),
            host_waiting: AtomicU64::new(0),
            invoke_waiting: AtomicU64::new(0),
            suspended: AtomicU64::new(0),
            nested_invocations: AtomicU64::new(0),
            init_waiting: AtomicU64::new(0),
            run: NEXT_RUN.fetch_add(1, Ordering::Relaxed),
        }
    }

    /// Measure this run's memory from HERE: the faulted pages of this run's own thread, and what
    /// this process is holding, as they are now — which is what its ceiling judges the run's own
    /// growth against ([`Held`]).
    ///
    /// Called by the HOST only ([`drive`]), once the interpreter is standing and before a
    /// line of the run's own code has been read, so what it measures is the memory the run
    /// itself takes and not the environment this emulator built for it. It is deliberately
    /// not on the module the guest can reach: a run that could re-take its own baseline
    /// could hold the ceiling's worth of memory again after every call.
    pub(super) fn measure_memory_from_here(&self) {
        self.held.measure_from_here();
    }

    /// Begin STANDING THE ENVIRONMENT UP: from here the deadline is the span this emulator
    /// may spend on that work ([`super::super::ENVIRONMENT_BUILD_SPAN`]) and not a span of the run's
    /// own, because none of the function's code has been read yet — building the interpreter,
    /// narrowing its native surface and evaluating this emulator's own runtime is this
    /// process's work on whatever host it is running on, and the function's `Timeout` and the
    /// span an initialization is allowed bound the GUEST's doing instead.
    ///
    /// Called by the HOST, before the interpreter is built ([`Prepared::start`]), and
    /// reachable from no guest code: a run served in an environment that is already standing
    /// never reaches it, because there is nothing to build for it.
    pub(super) fn begin_provisioning(&self) {
        *self.deadline.lock().unwrap_or_else(PoisonError::into_inner) =
            self.clock.now() + super::super::ENVIRONMENT_BUILD_SPAN;
    }

    /// Begin the INIT phase: the span an initialization is allowed runs from HERE — the
    /// instant the environment is standing and nothing of the run's own code has been read —
    /// so what the deadline measures is the module-level code of the deployment package
    /// rather than the environment this emulator built to read it in.
    ///
    /// The same instant the run's memory baseline is taken at
    /// ([`Self::measure_memory_from_here`]), and for the same reason: a span this process
    /// spent on its own interpreter is no more the run's doing than a page that interpreter
    /// faulted in. What the deadline then allows is the two spans [`Self::new`] states — the
    /// initialization's own and the function's `Timeout` it is retried under.
    ///
    /// Called by the HOST, from the one place that knows the environment is standing
    /// ([`initialize`]), and reachable from no guest code.
    pub(super) fn begin_initialization(&self) {
        *self.deadline.lock().unwrap_or_else(PoisonError::into_inner) =
            self.clock.now() + super::super::INIT_PHASE_HOST_SPAN.saturating_add(self.host_span());
    }

    /// Begin the INVOKE phase: the handler's deadline runs from HERE, so what the deadline
    /// measures is the handler's own work rather than the execution environment this
    /// emulator built to run it in — the interpreter, the runtime and the import of the
    /// handler's own module, none of which the function's `Timeout` bounds. Answers when
    /// that deadline falls, in milliseconds since the epoch, which is what the handler is
    /// told it has left.
    ///
    /// Called by the HOST, between the two calls it makes into the runtime ([`drive`]), and
    /// reachable from no guest code. It is ONE-SHOT and moves NOTHING but this one deadline
    /// besides: a second call answers the same instant, and no memory baseline, step count
    /// or latched stop is touched.
    pub(super) fn start(&self) -> i64 {
        if self.spending.swap(true, Ordering::SeqCst) {
            return self.deadline_epoch_ms.load(Ordering::Relaxed);
        }
        *self.deadline.lock().unwrap_or_else(PoisonError::into_inner) =
            self.clock.now() + self.host_span();
        // What the handler is TOLD it has left is a host wall-clock instant rather than a
        // bound: the bound is the deadline above, which this run's own clock is read for.
        let epoch_ms = super::super::epoch_millis(SystemTime::now() + self.wall_clock);
        self.deadline_epoch_ms.store(epoch_ms, Ordering::Relaxed);
        epoch_ms
    }

    /// When the invocation being served is TOLD it is up, in milliseconds since the epoch, and
    /// `0` while no invoke phase has begun ([`Self::start`], [`Self::wait`], [`Self::suspend`],
    /// every one of which moves it).
    pub(super) fn deadline_told(&self) -> i64 {
        self.deadline_epoch_ms.load(Ordering::Relaxed)
    }

    /// Sample the run's DEADLINE from OUTSIDE it, and latch the stop when it is spent.
    ///
    /// Called by the host's own watch thread ([`watch_run`]) rather than by the interpreter,
    /// so what a run is stopped on is the host's own reading and not the guest's traced events:
    /// a long NATIVE call emits none, and this is what notices a run that has stopped producing
    /// them while it sits past its deadline. The stop is latched here and raised at the next
    /// event the interpreter does deliver, which is the only place an interpreter can be
    /// interrupted; the caller's own wait and abandoned-run accounting
    /// ([`super::super::run_invocation`]) answer the caller whatever the run goes on doing.
    ///
    /// MEMORY is not judged here, and cannot be: what one run holds is read against the faulted
    /// pages of its OWN thread, a reading only that thread can take ([`Self::past_run_ceiling`],
    /// read at every traced event). The reading a thread of the HOST can take on its own is the
    /// whole process's resident size, which is every run's, every standing environment's and the
    /// rest of this emulator's together — it BOUNDS what any one run can be holding and never
    /// says which run holds it ([`Held`]), so no run is stopped here. What the runs in flight may
    /// hold BETWEEN them is bounded where they are admitted
    /// ([`super::super::MAX_CONCURRENT_RUN_MEMORY_MB`]), and what the environments standing idle may
    /// hold is bounded by the pool that keeps them ([`super::super::warm_pool`]).
    ///
    /// The deadline judged is the one of the PHASE the run is in: a run still initializing
    /// its execution environment is judged against the span that initialization is allowed
    /// ([`super::super::INIT_PHASE_LIMIT`]), and one whose handler is running against the
    /// function's own `Timeout` — so neither phase is unbounded and neither is charged the
    /// other's span.
    pub(super) fn watch(&self) {
        if self.stopped().is_some() {
            return;
        }
        // The HOST's own time this run may take, which is the bound a run whose own clock
        // this host's time does not move is bounded on this host by — and the reading that
        // notices one sitting in a long NATIVE call, because no traced event is coming.
        if self.clock.past_host_ceiling() {
            self.breach(Stop::HostCeiling);
            return;
        }
        if self.clock.now() >= self.deadline()
            || self.past_the_configured_timeout()
            || self.past_the_init_limit()
        {
            self.breach(self.deadline_stop());
        }
    }

    /// WHICH bound ended a run whose deadline has fallen ([`super::super::stop_at_a_fallen_deadline`]):
    /// the function's own `Timeout` for a run that really had the whole span its configuration
    /// allows it — its own work plus the waits it asked for — and the most of this host's time
    /// one run may take for one this emulator gave up on sooner.
    ///
    /// An INITIALIZATION is judged against the span that phase is allowed rather than against
    /// the function's `Timeout` ([`super::super::INIT_PHASE_LIMIT`]): a phase that really spent that
    /// span — the waits its module-level code asked for ([`Self::past_the_init_limit`]) — ran
    /// past a span of its own, so it is reported as the timeout it is. The deadline the phase
    /// is otherwise judged against is the two spans TOGETHER, with the function's own held to
    /// the most of this host one run may take ([`Self::host_span`]), so a run whose `Timeout`
    /// is the longer of the two was given up on for host time rather than having outlasted the
    /// span its configuration asks for — and is reported under that bound, for the same reason
    /// the handler's own phase is.
    pub(super) fn deadline_stop(&self) -> Stop {
        if self.initializing() {
            if self.past_the_init_limit() {
                return Stop::Deadline;
            }
            return super::super::stop_at_a_fallen_deadline(self.host_span(), self.wall_clock);
        }
        super::super::stop_at_a_fallen_deadline(self.spent_against_the_timeout(), self.wall_clock)
    }

    /// When the run must be over.
    pub(super) fn deadline(&self) -> Instant {
        *self.deadline.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The span of THIS HOST's own time the run may be held for: the span its function's
    /// `Timeout` allows it, held to the floor this emulator's own interpreting is allowed and to
    /// the most of this host one run may take ([`Clock::host_span`]).
    pub(super) fn host_span(&self) -> Duration {
        self.clock.host_span(self.wall_clock)
    }

    /// How much of the span its `Timeout` allows the handler this run has spent: the waits the
    /// handler asked for, the invocations it waited on, and the PROCESSOR time its own work has
    /// taken past what this emulator's interpreting is allowed
    /// ([`super::super::INTERPRETATION_HOST_FLOOR`]).
    pub(super) fn spent_against_the_timeout(&self) -> Duration {
        self.spent_at(self.remaining())
    }

    /// The same quantity, read against ONE reading of this run's clock: how much of the span
    /// its `Timeout` allows the handler it has spent when the run has `remaining` of its host
    /// deadline left.
    ///
    /// Taken as a parameter so a caller that reads the clock once — [`Self::wait`], which both
    /// charges a wait against the span and holds it inside what is left of the deadline — does
    /// its whole arithmetic at one instant: read twice, the gap between the two readings would
    /// be waived off every wait as a span no bound withheld.
    ///
    /// The span is the HANDLER's own doing and never this emulator's speed. A WAIT the handler
    /// asked for is charged in full, whether this host waited it out ([`Self::invoke_waiting`])
    /// or not ([`Self::waived_waiting`]), and so is an invocation it made and waited on
    /// ([`Self::nested_invocations`]); the rest of what the phase has taken is this emulator
    /// INTERPRETING the handler, which is charged only past the span that is allowed for it —
    /// so a handler whose own work is bounded is never reported to have run past its `Timeout`
    /// because this emulator interprets it slowly, while one that never ends spends that
    /// allowance and then its whole span.
    ///
    /// What that interpreting is READ as is the processor time the run's own thread was really
    /// given ([`Self::processor`]) and never a span of this host's clock, which passes for every
    /// thread of this process alike: a run whose thread is waiting for a loaded host to schedule
    /// it has done nothing, and nothing is what it is charged. A run DRIVEN against a clock of
    /// the host's own is charged the span that clock passed instead
    /// ([`Clock::charges_processor_time`]), because the readings of such a clock are the run's
    /// own doings already.
    pub(super) fn spent_at(&self, remaining: Duration) -> Duration {
        let waited = Duration::from_nanos(self.invoke_waiting.load(Ordering::Relaxed));
        let worked = if self.clock.charges_processor_time() {
            self.processor.spent()
        } else {
            self.host_span()
                .saturating_sub(remaining)
                .saturating_sub(waited)
        };
        worked
            .saturating_sub(self.clock.interpretation_allowance(self.wall_clock))
            .saturating_add(waited)
            .saturating_add(Duration::from_nanos(
                self.waived_waiting.load(Ordering::Relaxed),
            ))
            .saturating_add(Duration::from_nanos(
                self.nested_invocations.load(Ordering::Relaxed),
            ))
    }

    /// How much of the span this run's handler asked to WAIT for no host time passed over
    /// ([`Self::wait`]).
    ///
    /// A wait is charged to the function's `Timeout` in full and really passes on this host
    /// only up to [`super::super::GUEST_WAIT_HOST_SPAN`], so a run can answer with this much of its
    /// own execution span still to pass; the invocation holds the function's concurrency for
    /// that remainder too ([`super::super::super::execution_slot`]).
    pub(super) fn unwaited(&self) -> Duration {
        Duration::from_nanos(self.waived_waiting.load(Ordering::Relaxed))
    }

    /// Whether the handler has had the whole span its function's `Timeout` allows it, which is
    /// what a run reported to have run past its timeout ran past.
    pub(super) fn past_the_configured_timeout(&self) -> bool {
        self.spent_against_the_timeout() >= self.wall_clock
    }

    /// Whether the WORK this phase has done could already have spent the span its `Timeout`
    /// allows it — whether the processor time its thread was given is worth reading at all.
    ///
    /// The processor time a thread is given never exceeds the span it has been running for, and
    /// what a WAIT costs the span it costs whether this host waited it out or not, so a phase
    /// that has lasted less than its own span plus the allowance this emulator's interpreting
    /// is given cannot have spent that span on work — however fast the host is. Below that
    /// there is nothing a reading could decide, so none is taken ([`Processor`]); past it the
    /// run is read often enough to be stopped on the span it really outlasted.
    pub(super) fn work_could_be_spent(&self) -> bool {
        let elapsed = self.host_span().saturating_sub(self.remaining());
        elapsed
            >= self
                .clock
                .interpretation_allowance(self.wall_clock)
                .saturating_add(self.wall_clock)
    }

    /// Spend a WAIT the handler asked for.
    ///
    /// The span asked for is charged against what the function's `Timeout` allows the handler
    /// in FULL, so a handler that waits past its own `Timeout` runs out of it exactly as it
    /// does on AWS — the wait is cut at what is left of that span, and the next bound check
    /// stops the run on its deadline. The wait also REALLY passes on this host, up to
    /// [`super::super::GUEST_WAIT_HOST_SPAN`]: a wait is how time goes by for the caller, so a client
    /// that observes the run while it is in flight, or that measures how long the call took,
    /// sees the span the handler asked for. What is left of a wait longer than that is time
    /// the run has spent without the host waiting it out, which is what keeps a handler
    /// waiting far longer than this host may hold a run answering at all.
    ///
    /// The caller states what the guest asked for; no guest code decides how much of it the
    /// host spends.
    pub(super) fn wait(&self, asked: Duration) {
        // A wait taken inside a cooperative thread's body is held to what that body has left
        // of its own slice ([`super::super::guest_thread::held_inside_the_slice`]): what such a body
        // waits for can only be produced by another thread of the same invocation, which does
        // not run while it waits, so the span it asked for is not a span the invocation spends.
        let asked = super::super::guest_thread::held_inside_the_slice(asked);
        if self.initializing() {
            self.wait_in_init(asked);
            return;
        }
        // ONE reading of the run's clock answers both halves of the decision below, so the
        // span the wait is charged and the span it is held for are of the same instant: read
        // twice, the sliver of time between the two readings would be waived off every wait as
        // though a bound had withheld it, and the invocation would hold its slot past a run
        // this host waited out in full ([`Self::unwaited`]).
        let remaining = self.remaining();
        let allowed = self.wall_clock.saturating_sub(self.spent_at(remaining));
        let held = asked.min(allowed);
        let host_left = super::super::GUEST_WAIT_HOST_SPAN
            .saturating_sub(Duration::from_nanos(self.host_waiting.load(Ordering::Relaxed)));
        let really = held.min(remaining).min(host_left);
        self.host_waiting
            .fetch_add(nanoseconds(really), Ordering::Relaxed);
        // What this host really waited out inside the handler's own phase: the handler's own
        // time rather than this emulator's speed, so it is charged to the function's `Timeout`
        // in full ([`Self::spent_at`]).
        self.invoke_waiting
            .fetch_add(nanoseconds(really), Ordering::Relaxed);
        self.waived_waiting
            .fetch_add(nanoseconds(held.saturating_sub(really)), Ordering::Relaxed);
        // What the handler is TOLD it has left is read against this HOST's wall clock
        // (`get_remaining_time_in_millis` subtracts the current instant from the instant below),
        // and that clock does not move over a span this host did not wait out — so the instant
        // the handler was told about moves BACK by exactly the span that was waived. A wait is
        // charged to the function's `Timeout` in full, so what the handler reads it has left of
        // that `Timeout` falls by the whole span it asked to wait for, however much of it this
        // host really spent.
        let waived = held.saturating_sub(really);
        if !waived.is_zero() {
            let told = self.deadline_epoch_ms.load(Ordering::Relaxed);
            if told > 0 {
                self.deadline_epoch_ms.store(
                    told.saturating_sub(i64::try_from(waived.as_millis()).unwrap_or(i64::MAX)),
                    Ordering::Relaxed,
                );
            }
        }
        self.clock.wait(really);
    }

    /// Spend a WAIT the run takes while the durable execution it is the run of is SUSPENDED:
    /// the wait for a CALLBACK of that execution to be signalled or for its window to close.
    ///
    /// Such a wait is the EXECUTION's and not the run's. A durable execution suspends while it
    /// waits for something outside itself — the invocation that started it is not the thing
    /// doing the waiting, and the execution continues when a client signals the callback or the
    /// window the callback was configured with closes — so neither the function's `Timeout` nor
    /// the most of this host one run may be held for is spent by it: the span is waited out and
    /// the run's own deadline moves with it, leaving what the handler has left exactly as it
    /// was.
    ///
    /// What one run may sit suspended for in all is this HOST's own bound
    /// ([`super::super::CALLBACK_SUSPENSION_CEILING`]), because what it holds open is an execution
    /// environment of this process: past it the span is a wait of the run's own
    /// ([`Self::wait`]) and the run's bounds end it, exactly as they end a handler that waits
    /// too long.
    ///
    /// The caller states the span; no guest code reaches it. Answers whether the span was spent
    /// SUSPENDED, which is what lets the seam tell the guest whether the wait between two
    /// readings has already been taken for it: a reading the host did not wait inside is one
    /// the guest has to wait after itself, so no loop of readings can spin.
    pub(super) fn suspend(&self, span: Duration) -> bool {
        let spent = Duration::from_nanos(self.suspended.load(Ordering::Relaxed));
        let suspended = span.min(super::super::CALLBACK_SUSPENSION_CEILING.saturating_sub(spent));
        if suspended.is_zero() {
            self.wait(span);
            return false;
        }
        self.suspended
            .fetch_add(nanoseconds(suspended), Ordering::Relaxed);
        // The deadline moves BEFORE the span is waited out, so the host's own watch over the
        // run does not read a deadline the suspension has not been credited to yet.
        {
            let mut deadline = self.deadline.lock().unwrap_or_else(PoisonError::into_inner);
            *deadline += suspended;
        }
        // And so does the instant the handler is TOLD it has until: a resumed execution has the
        // span its function is configured for, not what a client's signalling took off it.
        let told = self.deadline_epoch_ms.load(Ordering::Relaxed);
        if told > 0 {
            self.deadline_epoch_ms.store(
                told.saturating_add(i64::try_from(suspended.as_millis()).unwrap_or(i64::MAX)),
                Ordering::Relaxed,
            );
        }
        self.clock.wait(suspended);
        // Whatever the ceiling no longer covered is a wait of the run's own.
        let charged = span.saturating_sub(suspended);
        if !charged.is_zero() {
            self.wait(charged);
        }
        true
    }

    /// Hold this run's deadline open for a nested INVOCATION it is about to make and wait for,
    /// which it may be held inside for `granted`.
    ///
    /// A handler that invokes a Lambda function synchronously is BLOCKED while that function
    /// runs: the host time the wait takes is spent by the INVOKED run, which this emulator
    /// bounds on its own ceiling and in its own concurrency slot, so charging it to this run's
    /// ceiling too would spend one span of host time twice — and would give up on a chain of
    /// legitimately bounded invocations before the depth that bounds such a chain
    /// (`crate::state::recursion`) is reached. So the deadline is held open for the span the
    /// call may take, and [`Self::closing_a_nested_invocation`] settles it with the span the
    /// call really took.
    ///
    /// The deadline moves BEFORE the call is made, for the same reason a suspension's does: the
    /// host's own watch over this run must not read a deadline the wait has not been credited
    /// to yet. What the handler is TOLD it has left does not move — an invocation's own span
    /// runs down while it waits for the one it called, exactly as it does on AWS.
    pub(super) fn opening_a_nested_invocation(&self, granted: Duration) {
        let mut deadline = self.deadline.lock().unwrap_or_else(PoisonError::into_inner);
        *deadline += granted;
    }

    /// Settle the grant [`Self::opening_a_nested_invocation`] held open: the span the call
    /// really took is charged to the function's own `Timeout` (which is what a caller waiting
    /// on an invocation spends of its own span) and the rest of the grant is given back.
    pub(super) fn closing_a_nested_invocation(&self, granted: Duration, spent: Duration) {
        {
            let mut deadline = self.deadline.lock().unwrap_or_else(PoisonError::into_inner);
            *deadline -= granted.saturating_sub(spent.min(granted));
        }
        self.nested_invocations
            .fetch_add(nanoseconds(spent), Ordering::Relaxed);
    }

    /// Spend a WAIT the code OUTSIDE the handler asked for: one taken while the execution
    /// environment is still being initialized.
    ///
    /// The INIT phase is not bounded by the function's `Timeout` — "the amount of time that
    /// Lambda allows a FUNCTION to run" is the handler's span — but it is not unbounded
    /// either: the phase "is limited to 10 seconds" ([`super::super::INIT_PHASE_LIMIT`]), so a wait
    /// taken outside the handler is cut at what is LEFT of that span, counted against it, and
    /// the initialization is given up on once it has spent the whole of it
    /// ([`Self::past_the_init_limit`]) — which is what a caller of a function whose
    /// initialization outlasts that span is answered, rather than a result the initialization
    /// never reached.
    ///
    /// How much of THIS HOST's own time passes over it is bounded as it is for the handler's
    /// own waits ([`super::super::GUEST_WAIT_HOST_SPAN`]).
    pub(super) fn wait_in_init(&self, asked: Duration) {
        let spent = Duration::from_nanos(self.init_waiting.load(Ordering::Relaxed));
        let held = asked.min(super::super::INIT_PHASE_LIMIT.saturating_sub(spent));
        let host_left = super::super::GUEST_WAIT_HOST_SPAN
            .saturating_sub(Duration::from_nanos(self.host_waiting.load(Ordering::Relaxed)));
        let really = held.min(host_left);
        self.host_waiting
            .fetch_add(nanoseconds(really), Ordering::Relaxed);
        // The span the initialization ASKED for is what it spends of its phase, so a wait
        // reaching past the phase's span spends the rest of that span and no more: what
        // follows is the phase being given up on rather than a longer phase.
        self.init_waiting.fetch_add(
            nanoseconds(asked.min(super::super::INIT_PHASE_LIMIT)),
            Ordering::Relaxed,
        );
        self.clock.wait(really);
    }

    /// Whether the run is still INITIALIZING its execution environment: the invoke phase has
    /// not begun ([`Self::start`]), so the code running is the deployment package's own
    /// module-level code rather than the handler.
    pub(super) fn initializing(&self) -> bool {
        !self.spending.load(Ordering::SeqCst)
    }

    /// Whether an initialization still in flight has spent the whole span the INIT phase is
    /// allowed ([`super::super::INIT_PHASE_LIMIT`]).
    ///
    /// Read from what the initialization ASKED to wait for ([`Self::wait_in_init`]) rather
    /// than from this host's own clock, so the phase is judged on what the package's code did
    /// and not on how long this emulator took to build the interpreter it runs in.
    pub(super) fn past_the_init_limit(&self) -> bool {
        self.initializing()
            && Duration::from_nanos(self.init_waiting.load(Ordering::Relaxed))
                >= super::super::INIT_PHASE_LIMIT
    }

    /// Spend one traced event: `None` to carry on, `Some(stop)` for the bound that is now
    /// breached.
    pub(super) fn step(&self) -> Option<Stop> {
        if let Some(stop) = self.stopped() {
            return Some(stop);
        }
        let left = self.steps.fetch_sub(1, Ordering::Relaxed);
        if left == 0 {
            return Some(self.breach(Stop::Steps));
        }
        // What the HANDLER's own work has spent of the processor, taken HERE because this is
        // the run's own thread and a reading of another thread's processor time is no reading
        // of this run at all ([`Processor`]). Its BASELINE is taken at the first event of the
        // handler's own phase, so the figure covers the whole of that phase; a reading after it
        // is taken only once the phase could have spent the span its `Timeout` allows
        // ([`Self::work_could_be_spent`]) and then every so many events, so a handler that
        // answers inside its span costs this host one reading in all.
        if self.clock.charges_processor_time()
            && !self.initializing()
            && (!self.processor.measured()
                || (left.is_multiple_of(PROCESSOR_SAMPLE_EVENTS) && self.work_could_be_spent()))
        {
            self.processor.sample();
        }
        // The host time this run may take, read from this host's own clock whatever clock the
        // run's deadline is read against ([`Clock::within`]).
        if self.clock.past_host_ceiling() {
            return Some(self.breach(Stop::HostCeiling));
        }
        if self.clock.now() >= self.deadline()
            || self.past_the_configured_timeout()
            || self.past_the_init_limit()
        {
            return Some(self.breach(self.deadline_stop()));
        }
        // The run's OWN memory is sampled at EVERY traced event, so there is no sampling
        // interval for an allocating guest to outrun: the faulted pages of this run's own
        // thread are a counter this process already keeps, and they are the only reading that
        // belongs to this one run. What this PROCESS holds bounds that reading and is taken on
        // its own interval ([`Held`]), because it is one reading for every run of this process
        // rather than this run's.
        if self.past_run_ceiling() {
            return Some(self.breach(Stop::Memory));
        }
        None
    }

    /// Hold `bytes` of what this run has faulted in to be the environment's READ-ONLY
    /// FILESYSTEM rather than the function's memory.
    ///
    /// `/var/task` and `/opt` are a disk on the real runtime, exactly as `/tmp` is: "the amount
    /// of memory available to your function at runtime" is what `MemorySize` states, while the
    /// deployment package and the layers Lambda extracts beside it are bounded by the unzipped
    /// deployment package quota instead ([`super::super::package::MAX_UNZIPPED_BYTES`]) — so a function
    /// whose layers ship more than its `MemorySize` runs there. This emulator holds those
    /// entries in this process's memory ([`MountedFiles`]), on the thread the run happens on
    /// and before the run's own start is marked, so the reading the ceiling is judged on leaves
    /// them out — without it, every function whose package and layers are larger than its
    /// configured memory is ended before a line of its handler is read.
    ///
    /// The figure is the HOST's: it is the size of what this process really holds for those
    /// mounts, which no guest states and which is already bounded where the archives are read
    /// ([`super::super::package::ReadBudget`]). It stops counting where the run's own baseline begins
    /// ([`Held::measure_from_here`]), which leaves those bytes out by itself.
    pub(super) fn holds_the_environments_filesystem(&self, bytes: u64) {
        self.held.discount_filesystem(bytes);
    }

    /// Hold `bytes` of what this run has faulted in to be the function's EPHEMERAL STORAGE
    /// rather than its memory.
    ///
    /// `/tmp` is a DISK on the real runtime and its bytes are not what `MemorySize` bounds:
    /// "Each Lambda function receives an ephemeral /tmp directory", sized by
    /// `EphemeralStorage.Size` on its own. This emulator holds those bytes in this process's
    /// memory, so the run's own filesystem reports what it wrote there and the reading the
    /// memory ceiling is judged on leaves that much out ([`Held::discount`]) — without it, a
    /// function filling the `/tmp` it is configured for would be reported as running out of
    /// memory it never allocated.
    ///
    /// What a run may have left out is the HOST's to decide and is bounded TWICE, so no figure
    /// a guest states moves a bound: by the size that function's own configuration states, and
    /// by the pool the runs of this process share ([`claimed_from_the_ephemeral_pool`]). A run
    /// that reports more than it wrote therefore gains at most the storage its configuration
    /// already allows it, the runs in flight together gain at most that pool, and every grant
    /// goes back when the run's bounds are dropped.
    pub(super) fn wrote_to_ephemeral_storage(&self, bytes: u64) {
        let granted = self.ephemeral_granted.load(Ordering::Relaxed);
        let wanted = granted
            .saturating_add(bytes)
            .min(self.ephemeral_bytes)
            .saturating_sub(granted);
        if wanted == 0 {
            return;
        }
        let held = granted.saturating_add(claimed_from_the_ephemeral_pool(wanted));
        self.ephemeral_granted.store(held, Ordering::Relaxed);
        // The WHOLE of what this run has been granted, which is the absolute figure that seam
        // takes ([`Held::discount_storage`]) rather than what the grant just grew by.
        self.held.discount_storage(held);
    }

    /// Whether the run has grown past its own ceiling, sampled from OUTSIDE the guest: the
    /// interpreter exposes no allocation seam, so the bound is read from this thread's faulted
    /// pages since the host marked the run's own start ([`Self::measure_memory_from_here`]),
    /// bounded by what this whole process has grown by over the same stretch — the two readings
    /// [`Held`] takes the smaller of, so a run is ended for the memory it HOLDS and never for
    /// the memory it has moved through a buffer and given back.
    pub(super) fn past_run_ceiling(&self) -> bool {
        self.held.sample() > self.memory_bytes
    }

    /// The MOST memory this run was measured holding, in bytes ([`Held::max_bytes`]).
    ///
    /// Called on the run's own thread, where the reading is this run's.
    pub(super) fn max_memory_bytes(&self) -> u64 {
        self.held.max_bytes()
    }

    /// Latch `stop` as the run's answer and report it.
    pub(super) fn breach(&self, stop: Stop) -> Stop {
        let mut latched = self.stopped.lock().unwrap_or_else(PoisonError::into_inner);
        let already = *latched.get_or_insert(stop);
        self.breached.store(true, Ordering::Relaxed);
        already
    }

    /// The bound this run breached, if it breached one.
    #[must_use]
    pub fn stopped(&self) -> Option<Stop> {
        if !self.breached.load(Ordering::Relaxed) {
            return None;
        }
        *self.stopped.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How long the run has left.
    pub(super) fn remaining(&self) -> Duration {
        self.deadline().saturating_duration_since(self.clock.now())
    }

    /// How long ONE CALL the guest is making may be held for: what the run has left, held
    /// inside what a cooperative thread's body has left of its own slice
    /// ([`super::super::guest_thread::held_inside_the_slice`]).
    ///
    /// The reading every blocking seam of this runtime takes its span from, so a long poll a
    /// thread's body makes is answered inside that body's own slice instead of holding the
    /// invocation until its deadline — what such a call waits for can only be produced by
    /// another thread of the same invocation, which does not run while it waits.
    pub(super) fn remaining_for_a_call(&self) -> Duration {
        super::super::guest_thread::held_inside_the_slice(self.remaining())
    }

    /// How long ONE nested INVOCATION the guest is making may be held for: what the function's
    /// own `Timeout` has left, held inside a cooperative thread's own slice as every other
    /// blocking seam is.
    ///
    /// A nested invocation is bounded by the span its CALLER has left of its own `Timeout`,
    /// which is what bounds it on AWS — and not by what this run has left of this host's
    /// ceiling on one run, because the host time the call takes is the invoked run's and
    /// bounded there ([`Self::opening_a_nested_invocation`]). The two agree once the call has
    /// answered: the span it took is charged to that same `Timeout`.
    pub(super) fn remaining_for_a_nested_invocation(&self) -> Duration {
        super::super::guest_thread::held_inside_the_slice(
            self.wall_clock
                .saturating_sub(self.spent_against_the_timeout()),
        )
    }
}

impl Drop for Bounds {
    /// Give the run's grant out of the ephemeral pool back, so what the runs of this process
    /// have left out of their memory readings is what the runs still in flight were granted.
    fn drop(&mut self) {
        let granted = self.ephemeral_granted.load(Ordering::Relaxed);
        if granted > 0 {
            EPHEMERAL_POOL.fetch_sub(granted, Ordering::SeqCst);
        }
    }
}

/// How much of this process's memory the runs in flight may leave out of their own memory
/// readings TOGETHER, as the ephemeral storage their functions are configured for
/// ([`Bounds::wrote_to_ephemeral_storage`]).
///
/// The per-run bound is that function's own `EphemeralStorage.Size`; this is the bound on the
/// SUM, so what this process may be made to hold does not grow with the number of invocations
/// that are writing to their `/tmp` at once. It is the same figure one environment may hold
/// there at all ([`super::super::MAX_EPHEMERAL_HELD_BYTES`]), and the runs share it: a run that cannot
/// be granted its share is judged on its memory ceiling like any other run, which stops it.
pub(super) static EPHEMERAL_POOL: AtomicU64 = AtomicU64::new(0);

/// Claim up to `wanted` bytes of that pool, answering how much of it was granted.
///
/// The claim is RETRIED against what the pool really holds — the exchange calls the closure
/// again on the value it observed — and what it answers is what was really added: a claim the
/// pool had no room for grants nothing rather than being reported as a grant nothing accounted
/// for. So the bytes the runs in flight leave out of their own readings together stay inside
/// the ceiling however many of them claim at once, which is what this pool is for.
pub(super) fn claimed_from_the_ephemeral_pool(wanted: u64) -> u64 {
    let mut granted = 0;
    let committed = EPHEMERAL_POOL.try_update(Ordering::SeqCst, Ordering::SeqCst, |held| {
        granted = wanted.min(super::super::MAX_EPHEMERAL_HELD_BYTES.saturating_sub(held));
        (granted > 0).then(|| held.saturating_add(granted))
    });
    match committed {
        Ok(_) => granted,
        // The pool had no room for this claim at the value the exchange last observed, so
        // nothing was added to it and nothing is granted.
        Err(_) => 0,
    }
}

/// A span in nanoseconds, for the counters the run's waits are accounted in: a span no
/// `u64` of nanoseconds can hold is counted as the longest one that fits, which is longer
/// than any run.
pub(super) fn nanoseconds(span: Duration) -> u64 {
    u64::try_from(span.as_nanos()).unwrap_or(u64::MAX)
}
