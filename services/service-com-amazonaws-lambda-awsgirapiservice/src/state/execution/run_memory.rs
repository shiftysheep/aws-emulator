// SPDX-License-Identifier: CC0-1.0

//! How much memory ONE run holds, as the HOST measures it.
//!
//! What a run is reported to have used is a reading, never an assumption, and it is the same
//! reading for every engine: the memory the run's own thread has faulted in since the instant
//! the host marked as this run's own — after the engine the handler runs in is standing and
//! before a line of the run's own code is read — bounded by what this whole process is HOLDING
//! over the leanest instant of that same stretch. So the figure covers the handler's work and
//! not the environment this emulator built to run it in, and it is comparable across the
//! engines ([`super::python`], [`super::node`]) because neither engine's own accounting is
//! what it comes from.
//!
//! WHY TWO READINGS, and why the smaller of them is the answer: what a run HOLDS is the quantity
//! a function's `MemorySize` bounds — "the amount of memory available to the function at
//! runtime" is a ceiling on what one run has at an instant, not on what it has moved through a
//! buffer over its life — and neither reading alone states it.
//!
//! * The faulted pages of the run's OWN thread are the only reading attributable to one run,
//!   which is what keeps the memory one invocation holds from ending another ([`Held`] is per
//!   run). But a fault count only ever RISES: a page the run touched, gave back and touched
//!   again is counted twice, so a handler that streams a payload through a buffer it releases
//!   each time — what every library that moves bytes in chunks does, the AWS SDK's managed
//!   transfers among them — would be charged the whole stream and ended for memory it is not
//!   holding.
//! * What this PROCESS is holding ([`::python_guest_substrate::process_held_bytes`], the bytes its
//!   allocator has handed out and not taken back) can never be less than what one of its runs
//!   holds, so it bounds the figure from the other side — but it is every run's and every standing
//!   environment's together, so it says nothing about which run holds it.
//!
//! Each is therefore an UPPER bound on what this run holds, and the smaller of the two is the
//! closest the host can come to the quantity itself: a run is ended for memory only where BOTH
//! readings say it holds more than its function allows.
//!
//! WHICH INSTANT the PEAK is read at: each reading peaks at an instant of its own, so the figure
//! the run is reported to have used is the smaller of the two READINGS' peaks and not the
//! greatest of their simultaneous minima ([`Held::max_bytes`]). A block of memory is counted by
//! the allocator the instant it is handed out and faulted in page by page as the run writes over
//! it, so the two readings reach the block's size at different moments and no single moment
//! shows both: a figure read moment by moment would state whatever the last look before the run
//! ended happened to catch, which is the block MINUS the pages written after it. Each peak still
//! bounds the quantity's own peak from above, so the smaller of them bounds it too and bounds it
//! more tightly than either alone — a run that moved a gigabyte through a buffer it released
//! each time still reads as holding the buffer, because what this process was holding never
//! peaked above it.
//!
//! For the process-wide half, that peak is the SPAN the process's own holding covered over the
//! run's stretch — its greatest reading less its least ([`Held::sample`] keeps both) — rather
//! than the greatest growth any single reading showed. The two differ because an engine reclaims
//! memory of its OWN in the same call that serves the run's allocation: what the process holds
//! dips and climbs inside one call, with no look in between, so a growth figure read afterwards
//! is the run's allocation less whatever the environment gave back. The least reading is taken
//! over the whole stretch, the last of them after the run has ended, so that dip is inside the
//! span whether or not any look fell in it.
//!
//! What the run put on a STORE this process keeps for it that is not the function's memory is
//! left out of both: the files a run writes to its function's ephemeral storage
//! ([`Held::discount_storage`]) are a disk on the real runtime and are held in this process's
//! memory here, so counting them would report a function as holding memory it is not. How much
//! may be left out is the HOST's own decision, bounded per run and for this process together
//! ([`super::python::Bounds::wrote_to_ephemeral_storage`]).
//!
//! The environment's own READ-ONLY FILESYSTEM is left out the same way
//! ([`Held::discount_filesystem`]): the entries of the deployment package and of the function's
//! layers are held by this process for the paths `/var/task` and `/opt` serve, and they are a
//! disk on the real runtime too — "the amount of memory available to your function at runtime"
//! bounds what the function's own code holds, while the package and the layers extracted beside
//! it are bounded by the unzipped deployment package quota. They are held before the run's own
//! start is marked, so what is discounted for them stops where that baseline begins
//! ([`Held::measure_from_here`]): past it the baseline already leaves them out.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// How many bytes of memory THIS thread has faulted in, as the host reports it.
///
/// The reading is the SHARED one of this emulator's Python substrate
/// ([`::python_guest_substrate::faulted_bytes`]), so what a run of a function's handler is
/// judged to hold and what a run of a MicroVM's guest is judged to hold are the same figure
/// taken the same way.
fn faulted_bytes() -> u64 {
    ::python_guest_substrate::faulted_bytes()
}

/// How much memory this PROCESS is holding right now, as its own allocator counts it — the other
/// half of the reading above ([`Held`]).
fn process_held_bytes() -> u64 {
    ::python_guest_substrate::process_held_bytes()
}

/// What ONE run holds of the host: the baseline the host took for it, and the greatest
/// reading taken since.
///
/// Every reading of the run's own thread is that THREAD's, so both the baseline and every sample
/// are taken on the thread the run happens on. The baseline is taken by the HOST and by no
/// guest-reachable call: a run that could re-take its own baseline could hold the ceiling's worth
/// of memory again after every call.
#[derive(Debug)]
pub(super) struct Held {
    /// What the run's thread had faulted in when the host marked the run's own start.
    baseline: AtomicU64,
    /// The LEAST this process was holding at any instant from that same start onwards, which is
    /// what the process-wide reading is taken against: a run cannot be holding more than this
    /// process has grown since the leanest instant of the run's own stretch, and taking it
    /// against the baseline alone would read a run as holding nothing at all once another run
    /// beside it gave its memory back.
    held_floor: AtomicU64,
    /// The GREATEST this process was holding at any instant from that same start onwards, which
    /// is the other end of the span the process-wide reading is taken over
    /// ([`Self::process_peak`]).
    held_ceiling: AtomicU64,
    /// The greatest reading taken of the pages the run's own thread has faulted in beyond that
    /// baseline.
    peak_faulted: AtomicU64,
    /// Whether that instant has been marked yet, which is the instant from which a reading
    /// says something about THIS RUN.
    measured: AtomicBool,
    /// What the run put on its EPHEMERAL STORAGE, which is a disk on the real runtime and is
    /// held in this process's memory here ([`Self::discount_storage`]).
    ///
    /// An ABSOLUTE figure of how much that store holds, never an increment: the faulted-page
    /// count it comes out of only ever rises, so the host publishes the whole of what it has
    /// granted the run each time it grants more.
    storage_discount: AtomicU64,
    /// What the ENVIRONMENT's own read-only filesystem holds, which is a disk on the real
    /// runtime too and is held in this process's memory here
    /// ([`Self::discount_filesystem`]).
    ///
    /// An ABSOLUTE figure of the same kind, published by its own host and kept APART from the
    /// one above so the two are left out TOGETHER ([`Self::discounted`]) rather than one
    /// standing in for the other.
    filesystem_discount: AtomicU64,
}

impl Held {
    /// A measurement of a run that has not reached its own code yet: the baseline stands at
    /// what this thread has faulted in now, and no reading of the run has been taken.
    pub(super) fn new() -> Self {
        Self {
            baseline: AtomicU64::new(faulted_bytes()),
            held_floor: AtomicU64::new(process_held_bytes()),
            held_ceiling: AtomicU64::new(0),
            peak_faulted: AtomicU64::new(0),
            measured: AtomicBool::new(false),
            storage_discount: AtomicU64::new(0),
            filesystem_discount: AtomicU64::new(0),
        }
    }

    /// Measure this run from HERE: what this thread has faulted in now is the baseline every
    /// later reading is taken against, and what this process holds now is where the
    /// process-wide reading starts from.
    pub(super) fn measure_from_here(&self) {
        self.baseline.store(faulted_bytes(), Ordering::Relaxed);
        let held = process_held_bytes();
        self.held_floor.store(held, Ordering::Relaxed);
        self.held_ceiling.store(held, Ordering::Relaxed);
        // Everything either store held before this instant is already outside every later
        // reading, because the baseline itself leaves it out — so neither is discounted any
        // further from here. Leaving a figure standing would take those bytes off the run's
        // reading TWICE and lift its ceiling by what the environment it runs in holds.
        self.storage_discount.store(0, Ordering::Relaxed);
        self.filesystem_discount.store(0, Ordering::Relaxed);
        // Last, so no reading is ever judged against a baseline that is still the one taken
        // when this measurement was built.
        self.measured.store(true, Ordering::SeqCst);
    }

    /// Hold `bytes` to be what the run's EPHEMERAL STORAGE holds rather than its own memory.
    ///
    /// `bytes` is an ABSOLUTE figure — the whole of what that store holds now, not what it just
    /// grew by — and it is only ever raised, because the faulted-page count it is taken out of
    /// only ever rises as well: pages this run touched for such a store stay counted after the
    /// run has given the store's bytes back, so a reading that stopped leaving them out would
    /// report them as the run's memory. How much may be left out is decided and bounded by the
    /// HOST before this is called ([`super::python::Bounds::wrote_to_ephemeral_storage`], which
    /// bounds it by the size the function is configured for and by the pool the runs of this
    /// process share), so no guest can discount memory of its own.
    pub(super) fn discount_storage(&self, bytes: u64) {
        self.storage_discount.fetch_max(bytes, Ordering::Relaxed);
    }

    /// Hold `bytes` to be what the ENVIRONMENT's own read-only filesystem holds rather than the
    /// run's memory — the entries of the deployment package and of the function's layers, which
    /// this process holds for the paths `/var/task` and `/opt` serve.
    ///
    /// The same ABSOLUTE unit as [`Self::discount_storage`], kept apart from it so the two
    /// stores are left out together rather than one standing in for the other, and published by
    /// the host that holds those entries
    /// ([`super::python::Bounds::holds_the_environments_filesystem`]), which is already bounded
    /// by the unzipped deployment package quota.
    pub(super) fn discount_filesystem(&self, bytes: u64) {
        self.filesystem_discount.fetch_max(bytes, Ordering::Relaxed);
    }

    /// What this thread has faulted in since the baseline that is NOT the run's own memory:
    /// both stores above, left out together.
    fn discounted(&self) -> u64 {
        self.storage_discount
            .load(Ordering::Relaxed)
            .saturating_add(self.filesystem_discount.load(Ordering::Relaxed))
    }

    /// Read what the run holds beyond its baseline, keep what the readings it is taken from
    /// reached, and report it.
    ///
    /// Before the run's own start was marked there is no reading that speaks for the run, so
    /// none is kept.
    pub(super) fn sample(&self) -> u64 {
        let discounted = self.discounted();
        let faulted = faulted_bytes()
            .saturating_sub(self.baseline.load(Ordering::Relaxed))
            .saturating_sub(discounted);
        let grown = self.process_grown(discounted);
        if self.measured.load(Ordering::Relaxed) {
            // The faulted-page reading's own peak, kept apart from the process-wide one: they
            // are reached at different instants, and the figure the run is reported on is the
            // smaller of the two peaks ([`Self::max_bytes`]). The process-wide reading keeps
            // both ENDS of its own span instead ([`Self::process_grown`]), so a dip no look
            // fell in is still inside it.
            self.peak_faulted.fetch_max(faulted, Ordering::Relaxed);
        }
        // What the run is holding right NOW, which is what a bound judged on this instant reads:
        // the smaller of the two readings taken together, so a run is ended for memory only
        // where both of them say it holds more than its function allows.
        faulted.min(grown)
    }

    /// How much this process is holding beyond the leanest instant of this run's own stretch,
    /// with the run's own non-memory store left out — the bound no run of this process can be
    /// holding more than.
    ///
    /// Both ENDS of the span are kept as the reading is taken: the floor falls with it and the
    /// ceiling rises with it, so the span the growth is read over is the whole of the run's own
    /// stretch. A process that gave memory back while this run was running is one whose later
    /// growth is read from there, and a run that then allocates is read as holding what it
    /// allocated rather than nothing at all.
    fn process_grown(&self, discounted: u64) -> u64 {
        let held = process_held_bytes();
        let floor = self.held_floor.fetch_min(held, Ordering::Relaxed);
        self.held_ceiling.fetch_max(held, Ordering::Relaxed);
        held.saturating_sub(floor.min(held))
            .saturating_sub(discounted)
    }

    /// The MOST this process was measured holding across the run's own stretch, over and above
    /// the LEAST it was measured holding across it — the process-wide half of the figure the run
    /// is reported on.
    ///
    /// Read as the span between the two ends rather than as the greatest growth one reading
    /// showed, for the reason the module documentation gives: the two ends are reached at
    /// different instants, and an engine that reclaims its own memory in the same call that
    /// serves the run's allocation moves them both with no look in between.
    fn process_peak(&self, discounted: u64) -> u64 {
        self.held_ceiling
            .load(Ordering::Relaxed)
            .saturating_sub(self.held_floor.load(Ordering::Relaxed))
            .saturating_sub(discounted)
    }

    /// The MOST memory the run was measured holding, in bytes: the smaller of the two readings'
    /// own peaks, taking one more reading here — so a run whose last stretch of work was not
    /// sampled is still reported on a reading that covers it.
    ///
    /// The two peaks are read APART and combined at the end, because each is reached at an
    /// instant of its own and each bounds the quantity's peak from above on its own (see the
    /// module documentation).
    pub(super) fn max_bytes(&self) -> u64 {
        self.sample();
        self.peak_faulted
            .load(Ordering::Relaxed)
            .min(self.process_peak(self.discounted()))
    }
}
