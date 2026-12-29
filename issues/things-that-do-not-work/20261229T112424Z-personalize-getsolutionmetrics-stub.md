Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize.get-solution-metrics-unknown-version-not-found
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize.get-solution-metrics-unknown-version-not-found|run#11|AssertionError|assert metrics == want, f"GetSolutionMetrics answered {metrics!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# Implement personalize GetSolutionMetrics: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSolutionMetrics

## Description
`GetSolutionMetrics` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/get_solution_metrics.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `GetSolutionMetrics` call, so each one unblocks only when `GetSolutionMetrics` works: `personalize.get-solution-metrics-unknown-version-not-found`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/get_solution_metrics.rs`. Replaying the corpus, the emulator refused the `GetSolutionMetrics` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_personalize_get_solution_metrics_unknown_version_not_found.py", line 78, in run
    assert metrics == want, f"GetSolutionMetrics answered {metrics!r}, expected {want!r}"
           ^^^^^^^^^^^^^^^
AssertionError: GetSolutionMetrics answered ('NotImplemented', 'operation GetSolutionMetrics is scaffolded but not implemented in this emulator', 501), expected ('ResourceNotFoundException', 'The given solution does not exist: arn:aws:personalize:us-west-2:000000000000:solution/sim2real-gsmsol-1300635abd62/0a1b2c3d', 400)

## Steps to Reproduce
Boot the personalize emulator
Call GetSolutionMetrics and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
