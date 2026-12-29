Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.automation-step-max-attempts-retries-until-success-and-stops-at-the-bound
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.automation-step-max-attempts-retries-until-success-and-stops-at-the-bound|_finish#11|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: f4ed941c81dfb88a69840e7fbe4e1dfe0ab0cb7b

# ssm Automation: the step-max-attempts check spends its whole budget in its own role wait before it ever polls the execution

> _Split out of `issues/things-that-now-work/20261218T090000Z-ssm-automation-five-behavioural-checks-still-report-a-started-execution-pending.md`
> (five keys, four of which now pass). This report carries the ONE replay key that does not, re-filed
> here so it is not recorded as working. A later fixer starts from here rather than from scratch._

## Operation
StartAutomationExecution

## Description
`ssm.automation-step-max-attempts-retries-until-success-and-stops-at-the-bound` raises
`AssertionError: automation still 'InProgress' after -0s`. The `-0s` is the budget the check had
LEFT when it first polled the execution: it had already spent the whole of it, so the automation
was given no wait at all. The four sibling checks of the same report — including one whose runbook
chains four `aws:executeAwsApi` steps — now pass, and an execution of such a runbook settles in
about a second, so what remains is not the parked-run path those share.

AWS: recorded behaviour only. A step the runbook gave a `maxAttempts` above one is run again after
a try that failed, a later try that succeeds carries the walk on, and a step whose tries are spent
fails the execution — all within the span the check allows.

Emulator: the execution is started and reports `InProgress`; the check has no budget left to poll
it a second time.

## What a fix attempt established (2026-12-29)

* The budget is spent inside the check's own `_await_role` helper, which retries with
  `time.sleep(min(2 ** attempt, 16))` — the replay attributes a probe run's failure to
  `ssm.automation-step-max-attempts-retries-until-success-and-stops-at-the-bound|_await_role#11|Timeout|time.sleep(min(2 ** attempt, 16))`.
  Whatever that helper waits for never becomes true in this emulator: with roughly 1+2+4+8+16+16 s
  of backoff it consumes the whole 60 s the harness allows, and the check then polls the execution
  once.
* It is tied to the RETRIED runbook rather than to the role alone: a probe that failed the first
  step of every runbook declaring `maxAttempts > 1` — and nothing else — moved the failure from
  `_finish` into `_await_role` itself, so the helper starts and watches an execution of that same
  runbook.
* It is NOT the defect the sibling checks shared. The service's own clock now makes its first pass
  when it is armed, and a call that reports one execution performs the API-call runs that execution
  is owed, so a parked step no longer waits for a background task; the four sibling keys pass on
  that change alone.
* Two shapes are worth testing next, and neither could be settled from inside the emulator: that
  the helper waits to OBSERVE the retried step `InProgress` (a run this emulator performs in
  milliseconds is never observed there, which is the same shape as cause 4 of
  `20261226T232717Z-ssm-automation-4-causes-runbook-parameter-bound-refusals.md`), or that it waits
  for the step's call AS the runbook's `AutomationAssumeRole` to stop being refused — in which case
  the divergence is whatever refuses that call, and
  `services/service-com-amazonaws-ssm-amazonssm/tests/all/automation_assume_role_session.rs`
  (which passes) is the shape it should take.

## Steps to Reproduce
1. Replay `ssm.automation-step-max-attempts-retries-until-success-and-stops-at-the-bound` and read
   what its `_await_role` helper polls and with what deadline — that, rather than the status in the
   message, is what the next attempt needs.
2. For comparison, the same plane through the front door:
   `services/service-com-amazonaws-ssm-amazonssm/tests/all/automation_step_max_attempts_retries.rs`
   runs a step whose tries are given and spent, and
   `…/automation_typed_outputs_feed_the_next_step.rs` runs a four-step API chain; both settle in
   about a second.
