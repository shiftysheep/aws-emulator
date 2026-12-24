// SPDX-License-Identifier: CC0-1.0

//! WHETHER a wave of containers started together RUNS together, when each of their programs is
//! given to the contained interpreter an image built on a language runtime invokes.
//!
//! The RULE under test: **how many of a workload's containers run at one instant is the COMPUTE
//! PLANE's to decide — the vCPUs a compute environment publishes, the capacity a desired count asks
//! for — so the places this process holds for the interpreters it stands up are a bound on its own
//! MEMORY and never a narrower concurrency: every container of a wave started together is running
//! at the same instant, whatever the host's own speed.**
//!
//! Why it matters: a container's program is a container's program whichever language it is written
//! in. A narrower ceiling here would hold the containers of a caller that starts many Python ones —
//! the children of a wide array job, the tasks of a fanned-out workload — behind one another, each
//! waiting for a container ahead of it to finish, while the very same containers running a shell
//! program all ran together; a client that places as many containers as its capacity admits would
//! then wait out that serialisation once per container, with nothing about either program
//! accounting for the difference.
//!
//! The rows differ along what the rule generalises over: how WIDE the wave is — a pair, a handful,
//! and the sixteen quarter-vCPU containers four published vCPUs of a compute environment hold at
//! once, which is the width a sharded fan-out workload places.
//!
//! Nothing here asserts on elapsed time. Each program is HELD at a gate until the whole wave has
//! reached it, under a generous deadline, so what is read is whether the members were in flight
//! together at all — a host with fewer cores than the wave has members runs every member of it more
//! slowly and still runs them all at once.

use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::{
    guest_python_program, perform_guest_python, ContainerGuestPython, GuestConsoleLines,
    GuestPythonOutcome, GuestPythonRun, GUEST_HOST_CEILING, MAX_CONCURRENT_GUEST_PROGRAMS,
};

/// The line every program of a wave writes once it is RUNNING, which is what the gate below counts.
const REACHED: &str = "RUNNING";

/// How long one program of a wave waits at the gate for the rest of its wave to reach it.
///
/// Generous: it is not a reading of how FAST a wave runs, only of whether the members are in flight
/// TOGETHER at all, which is decided by the places this process holds
/// ([`MAX_CONCURRENT_GUEST_PROGRAMS`]) and by nothing else.
const GATHERS_WITHIN: Duration = Duration::from_secs(60);

/// How long one look at the gate waits before the next.
const GATE_POLL: Duration = Duration::from_millis(20);

/// A console that HOLDS every program whose first line reaches it until the whole wave has reached
/// it, and records how many of them were inside at once.
///
/// The count is the observation: a wave whose members really run together has all of them inside at
/// one instant, and a wave this process serialises never has more than as many inside as it runs at
/// once, whatever the host's speed.
#[derive(Debug)]
struct Gate {
    /// How many programs the wave has.
    width: usize,
    /// How many are inside the gate right now, and the most there have ever been.
    inside: Mutex<(usize, usize)>,
    /// Woken as each program arrives, so the ones already waiting look again.
    arrived: Condvar,
}

impl Gate {
    fn of(width: usize) -> Self {
        Self {
            width,
            inside: Mutex::new((0, 0)),
            arrived: Condvar::new(),
        }
    }

    /// The most programs of this wave that were inside the gate at one instant.
    fn widest(&self) -> usize {
        self.inside.lock().unwrap_or_else(PoisonError::into_inner).1
    }
}

impl GuestConsoleLines for Gate {
    fn wrote(&self, _errors: bool, text: &str) {
        if text.trim() != REACHED {
            return;
        }
        let mut held = self.inside.lock().unwrap_or_else(PoisonError::into_inner);
        held.0 += 1;
        held.1 = held.1.max(held.0);
        self.arrived.notify_all();
        // Look again for the CONDITION — the whole wave inside — rather than waiting a span: the
        // last member to arrive finds it already met and nobody waits at all.
        let until = Instant::now() + GATHERS_WITHIN;
        while held.1 < self.width && Instant::now() < until {
            held = self
                .arrived
                .wait_timeout(held, GATE_POLL)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        held.0 -= 1;
    }
}

/// One row of the wave table: how many containers of one wave are started together.
#[derive(Debug)]
struct WaveRow {
    case: &'static str,
    width: usize,
}

const WAVE_ROWS: &[WaveRow] = &[
    WaveRow {
        case: "a pair of containers started together",
        width: 2,
    },
    WaveRow {
        case: "a handful of containers started together",
        width: 5,
    },
    WaveRow {
        case: "sixteen containers started together, what four published vCPUs hold",
        width: 16,
    },
];

/// The words after the interpreter that name `source` as the program to run.
fn invocation(source: &str) -> Vec<String> {
    vec!["-c".to_string(), source.to_string()]
}

/// RULE: every container of a wave started together is running at the same instant, so the places
/// this process holds for its interpreters are never a narrower concurrency than the compute plane
/// admits.
#[test]
fn a_wave_of_container_programs_started_together_runs_together() {
    for row in WAVE_ROWS {
        let case = row.case;
        assert!(
            row.width <= MAX_CONCURRENT_GUEST_PROGRAMS,
            "case {case:?}: this process must hold a place for every container of a wave of {}, it \
             holds {MAX_CONCURRENT_GUEST_PROGRAMS}",
            row.width
        );
        let gate: Arc<Gate> = Arc::new(Gate::of(row.width));
        let threads: Vec<_> = (0..row.width)
            .map(|_| {
                let console: Arc<dyn GuestConsoleLines> =
                    Arc::clone(&gate) as Arc<dyn GuestConsoleLines>;
                std::thread::spawn(move || {
                    let given = invocation(&format!("print({REACHED:?})"));
                    let program =
                        guest_python_program(&given).expect("the invocation names a program");
                    let environment: BTreeMap<String, String> = BTreeMap::new();
                    let files: BTreeMap<String, String> = BTreeMap::new();
                    perform_guest_python(
                        &GuestPythonRun {
                            interpreter: "python3",
                            program: &program,
                            environment: &environment,
                            working_directory: "/",
                            standard_input: None,
                            files: &files,
                            host_ceiling: GUEST_HOST_CEILING,
                            request: None,
                        },
                        &ContainerGuestPython::default(),
                        &console,
                    )
                })
            })
            .collect();
        let outcomes: Vec<GuestPythonOutcome> = threads
            .into_iter()
            .map(|thread| thread.join().expect("the container's own thread"))
            .collect();
        for (index, outcome) in outcomes.iter().enumerate() {
            assert!(
                matches!(outcome, GuestPythonOutcome::Ended { status: 0, .. }),
                "case {case:?}: container {index} of the wave ran its own program to its end, got \
                 {outcome:?}"
            );
        }
        let widest = gate.widest();
        assert_eq!(
            widest, row.width,
            "case {case:?}: every container of the wave must be running at one instant, got \
             {widest} of {} at the widest",
            row.width
        );
    }
}
