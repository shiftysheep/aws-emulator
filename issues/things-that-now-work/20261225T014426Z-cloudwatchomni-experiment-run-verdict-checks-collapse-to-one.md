Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatchomni-experiment-run-verdict-from-inline-rule
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatchomni-experiment-run-verdict-from-inline-rule cloudwatchomni-reported-experiment-run-results cloudwatchomni-reported-experiment-run-lifecycle
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni|CompleteExperimentRun|2xx->2xx|$.run.checks[*]
Issue-Key: cloudwatchomni|CompleteExperimentRun|2xx->2xx|$.run.checks[*].bound.max
Issue-Key: cloudwatchomni|CompleteExperimentRun|2xx->2xx|$.run.checks[*].decisive
Issue-Key: cloudwatchomni|CompleteExperimentRun|2xx->2xx|$.run.checks[*].metric.notScoredRate
Issue-Key: cloudwatchomni|CompleteExperimentRun|2xx->2xx|$.run.checks[*].observed
Issue-Key: cloudwatchomni|CompleteExperimentRun|2xx->2xx|$.run.checks[*].passed
Issue-Key: cloudwatchomni|CompleteExperimentRun|2xx->2xx|$.run.rule.contentHash
Issue-Key: cloudwatchomni|CompleteExperimentRun|2xx->2xx|$.run.verdictReason
Issue-Key: cloudwatchomni|GetExperimentRun|2xx->2xx|$.run.checks[*]
Issue-Key: cloudwatchomni|GetExperimentRun|2xx->2xx|$.run.checks[*].bound.max
Issue-Key: cloudwatchomni|GetExperimentRun|2xx->2xx|$.run.checks[*].decisive
Issue-Key: cloudwatchomni|GetExperimentRun|2xx->2xx|$.run.checks[*].metric.notScoredRate
Issue-Key: cloudwatchomni|GetExperimentRun|2xx->2xx|$.run.checks[*].observed
Issue-Key: cloudwatchomni|GetExperimentRun|2xx->2xx|$.run.checks[*].passed
Issue-Key: cloudwatchomni|GetExperimentRun|2xx->2xx|$.run.rule.contentHash
Issue-Key: cloudwatchomni|CompleteExperimentRun|2xx->2xx|$.run.summary.casesDone
Issue-Key: cloudwatchomni|GetExperimentRun|2xx->2xx|$.run.summary.casesDone
Issue-Key: cloudwatchomni|GetExperimentRun|2xx->2xx|$.run.caseRecordsWritten
Issue-Key: cloudwatchomni|GetExperimentRun|2xx->2xx|$.run.checks
Issue-Key: cloudwatchomni|GetExperimentRun|2xx->2xx|$.run.verdictReason
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: 9f4367b367b4d8809ae584763be906c4102ad9b1

# cloudwatchomni experiment run verdict checks collapse to one synthetic check, omitting rule gates and rule.contentHash

> _Note: this issue was identified against the code base at commit `9f4367b367b4d8809ae584763be906c4102ad9b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteExperimentRun

## Description
EIGHT distinct causes, all in the cloudwatchomni emulator, all grounded in replayed wire fixture steps. The shared fault is in the run-verdict evaluator: when a reported run that carries a rule ends, the emulator synthesises ONE VerdictCheck from its own pass/fail tally instead of emitting one check per gate of the rule, it never echoes the gate's metric union or bound, it never computes ExperimentRule.contentHash, and it rewords verdictReason. All eight causes must be closed before this issue is done.

NOTE ON RELATED OPEN ISSUES: 20261219T151456Z-cloudwatchomni-experiment-run-operations-are-unrouted-putexperimentrunresults-completeexperimentrun.md records that the run family was UNROUTED. The family is now routed and answers 200; none of the clusters below are marked owned by it, and none of its replay keys cover them. This issue is the record for the verdict/checks fidelity layer that is now reachable.

Cause 1 of 8: CompleteExperimentRun returns a single synthetic check for a two-gate rule, and inverts that check's outcome.
AWS: Smithy: ExperimentRunDetails.checks is a VerdictCheckList (@length max 22), documented "The result of checking each of the rule's gates"; ExperimentRule.gates is required, @length 1..20, "The run-level checks the run must meet to pass". Each VerdictCheck is "The result of checking one of the rule's gates when the run ended" and carries metric (RunMetric union: passRate | notScoredRate | evaluatorAverage | ...) required, bound (GateBound union: min | max | vsControl), observed, passed required, decisive required. So a rule with two gates yields two checks, in gate order, each echoing ITS gate's metric and bound, with observed computed for that metric and passed = whether observed satisfies that gate's bound; decisive marks the check that determined the verdict.
Emulator: exactly one entry in checks, with metric and bound absent, observed set to the run's pass rate rather than the first gate's metric, passed/decisive inverted relative to the first gate, and the second gate's check absent entirely.
Why: a client reading checks cannot tell which gate it is looking at (metric and bound are gone), sees a gate reported as failing that AWS reports as passing, and never learns the outcome of the remaining gates — CI gating built on per-gate results takes the wrong branch.
Fix: the CompleteExperimentRun handler's verdict evaluation (iterate the rule's gates and build one VerdictCheck per gate) and the VerdictCheck serializer, in the cloudwatchomni service crate.
Traces: cloudwatchomni-experiment-run-verdict-from-inline-rule#task#8.

Cause 2 of 8: the same collapsed-checks shape on a run whose gates all hold, plus a reworded verdictReason.
AWS: with every gate satisfied, checks lists one entry per gate (here a notScoredRate@max gate observed 0.0 passed true, and a passRate@min gate observed the run's pass rate, passed true, decisive false), and verdictReason is "a readable explanation of verdictReasonCode" — the recorded wording for an all-gates-held verdict is 'all checks passed' (fixed text, no variable part).
Emulator: one check only, with bound and metric missing, observed carrying the pass-rate value in the notScoredRate slot, the second gate's check absent, rule.contentHash absent, and verdictReason 'every gate of the rule held'.
Why: verdictReason is surfaced verbatim in consoles and CI logs, so an emulator-specific sentence breaks any client matching AWS's text; and the observed value reported against the wrong metric makes a passing notScoredRate gate look like it measured the pass rate.
Fix: the CompleteExperimentRun verdict evaluation and the verdictReason text table.
Traces: cloudwatchomni-experiment-run-verdict-from-inline-rule#task#10.

Cause 3 of 8: GetExperimentRun replays the same collapsed, inverted checks list for an ended run.
AWS: GetExperimentRun output run (ExperimentRunDetails, required) returns the SAME checks list the completion computed — one check per rule gate with metric, bound, observed, passed and decisive.
Emulator: the read-back carries the same single synthetic check with metric/bound missing, passed and decisive inverted, the second gate's check absent and rule.contentHash absent.
Why: the defect is in stored state, not only in the completion response, so re-reading a run never recovers the real per-gate results.
Fix: the run state that persists verdict checks, plus the GetExperimentRun serializer.
Traces: cloudwatchomni-experiment-run-verdict-from-inline-rule#task#11.

Cause 4 of 8: CompleteExperimentRun omits rule.contentHash.
AWS: Smithy: ExperimentRule.contentHash is "A SHA-256 hash of the rule's caseCriteria and gates, in the form sha256:<64 hex digits>. Output only; ignored on input", @pattern ^sha256:[0-9a-f]{64}$. Every response that echoes a run's rule carries it, computed over the rule's caseCriteria and gates (member order and explicit defaults do not affect it).
Emulator: run.rule.contentHash is absent from every response that echoes a rule.
Why: contentHash is how a client proves two runs were judged by the same rule; with it absent, baseline comparison and rule-drift detection cannot work, and the member's documented output-only contract is unmet.
Fix: the rule-canonicalisation/hash computation in the run state that stores a ReportedRunInfo.rule, surfaced by the CompleteExperimentRun and GetExperimentRun serializers.
Traces: cloudwatchomni-reported-experiment-run-lifecycle#task#7 (same cluster also carries the collapsed-checks shape of cause 1 for a pass-rate gate with bound min).

Cause 5 of 8: GetExperimentRun likewise omits rule.contentHash and replays the collapsed checks for a lifecycle run.
AWS: as cause 3 and cause 4 — the read-back of an ended run echoes both the full per-gate checks list and the rule with its contentHash.
Emulator: contentHash absent, one check instead of two, metric/bound absent, passed/decisive inverted on the surviving entry.
Why: same as causes 3 and 4; a client polling the run after completion never sees the data AWS stored.
Fix: run state persistence of rule hash and verdict checks.
Traces: cloudwatchomni-reported-experiment-run-lifecycle#task#8.

Cause 6 of 8: GetExperimentRun on a COMPLETED run returns no checks list at all, and no rule.contentHash.
AWS: once a run with a rule has ended, checks is populated (here two entries: a notScoredRate gate with bound max and a decisive=false pass, and an evaluatorAverage gate with bound min naming an evaluatorId) and run.rule.contentHash is the sha256:<64 hex> hash of the rule.
Emulator: $.run.checks is missing entirely and $.run.rule.contentHash is missing.
Why: a client that gates on the presence of checks for an ended run concludes the run was never judged against its rule.
Fix: the GetExperimentRun handler/serializer and the verdict state it reads.
Traces: cloudwatchomni-reported-experiment-run-results#task#8. (This cluster also reports run.caseRecordsWritten 0 where AWS reports the number of case records written; that counter's root cause is filed separately under the case-accounting issue for this service.)

Cause 7 of 8: the evaluatorAverage gate is dropped and its observed value is reported against the notScoredRate gate.
AWS: a rule whose gates are [notScoredRate @max, evaluatorAverage{evaluatorId} @min] yields two checks: the first with metric notScoredRate, bound max and observed the run's not-scored rate; the second with metric evaluatorAverage carrying the evaluatorId, bound min and observed that evaluator's average. verdictReason for an all-gates-held verdict reads 'all checks passed'.
Emulator: one check whose metric and bound are absent and whose observed is the evaluator average placed in the first slot, the evaluatorAverage check absent, rule.contentHash absent, and verdictReason 'every gate of the rule held'.
Why: the per-evaluator gate — the one a quality bar is usually expressed in — is simply not reported, and the value that is reported is attributed to the wrong metric.
Fix: the verdict evaluation's handling of the evaluatorAverage RunMetric variant and the per-gate check builder.
Traces: cloudwatchomni-reported-experiment-run-results#task#11.

Cause 8 of 8: CompleteExperimentRun on a re-reported run shows the same collapsed checks together with an inflated summary.casesDone.
AWS: completion of a run with a two-gate rule emits both checks (notScoredRate @max observed 0.0 passed true; evaluatorAverage @min observed the evaluator average passed true), rule.contentHash, verdictReason 'all checks passed', and summary.casesDone counting only the cases AWS counts as done.
Emulator: one check with metric/bound absent and the evaluator average in the notScoredRate slot, no second check, no contentHash, verdictReason 'every gate of the rule held', and casesDone larger than recorded.
Why: the verdict and the counters a consumer gates on are both wrong for the same run, so neither the gate outcome nor the case accounting can be trusted.
Fix: the verdict evaluation as above; the casesDone derivation is the subject of this service's case-accounting issue.
Traces: cloudwatchomni-reported-experiment-run-results#task#18.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, score_pct 82.3, 68 mismatched steps).
Cause 1 — CompleteExperimentRun, cloudwatchomni-experiment-run-verdict-from-inline-rule#task#8, status 200 both sides: $.run.checks[0].bound.max missing (expected 0.05); $.run.checks[0].metric.notScoredRate missing (expected {}); $.run.checks[0].observed expected 0.0, got 0.5; $.run.checks[0].passed expected False... expected True, got False; $.run.checks[0].decisive expected False, got True; $.run.checks[1] missing (expected {'bound': {'min': 0.75}, 'decisive': True, 'metric': {'passRate': {}}, 'observed': 0.5, 'passed': False}); $.run.rule.contentHash missing.
Cause 2 — CompleteExperimentRun, #task#10: $.run.checks[0].bound.max missing; $.run.checks[0].metric.notScoredRate missing; observed expected 0.0, got 1.0; $.run.checks[1] missing (expected {'bound': {'min': 0.75}, 'decisive': False, 'metric': {'passRate': {}}, 'observed': 1.0, 'passed': True}); $.run.rule.contentHash missing; $.run.verdictReason expected 'all checks passed', got 'every gate of the rule held'. 2 steps clustered.
Cause 3 — GetExperimentRun, #task#11: identical key set to cause 1 (checks[0].bound.max, metric.notScoredRate, observed 0.0 vs 0.5, passed True vs False, decisive False vs True, checks[1] missing, rule.contentHash missing).
Cause 4 — CompleteExperimentRun, cloudwatchomni-reported-experiment-run-lifecycle#task#7: rule.contentHash missing; checks[0].bound.max missing; checks[0].metric.notScoredRate missing; observed expected 0.0, got 0.3333333333333333; passed expected True, got False; decisive expected False, got True; checks[1] missing (expected {'bound': {'min': 0.5}, 'decisive': True, 'metric': {'passRate': {}}, 'observed': 0.3333333333333333, 'passed': False}); summary.casesDone expected 2, got 3.
Cause 5 — GetExperimentRun, #task#8: same keys, with rule.contentHash expected '{{rule_hash}}' (the fixture's shaped hash placeholder), got None.
Cause 6 — GetExperimentRun, cloudwatchomni-reported-experiment-run-results#task#8: $.run.checks missing entirely (expected [{'bound': {'max': 0.05}, 'decisive': False, 'metric': {'notScoredRate': {}}, 'observed': 0.0, 'passed': True}, {'bound': {'min': 3.0}, 'decisive': False, 'metric': {'evaluatorAverage': {'evaluatorId': 'helpfulness'}}, 'observed': <shaped>, 'passed': True}]); $.run.rule.contentHash missing (expected 'sha256:<64 hex>'); $.run.caseRecordsWritten expected 3, got 0.
Cause 7 — GetExperimentRun, #task#11: checks[0].bound.max missing; checks[0].metric.notScoredRate missing; observed expected 0.0, got 3.3333333333333335; checks[1] missing (the evaluatorAverage{helpfulness} @min 3.0 check); rule.contentHash missing; verdictReason expected 'all checks passed', got 'every gate of the rule held'.
Cause 8 — CompleteExperimentRun, #task#18: same key set as cause 7 plus summary.casesDone expected 1, got 3, with checks[1] expected {'bound': {'min': 3.0}, 'decisive': False, 'metric': {'evaluatorAverage': {'evaluatorId': 'helpfulness'}}, 'observed': 4.0, 'passed': True}.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Fixture cloudwatchomni-experiment-run-verdict-from-inline-rule: report results for a run whose inline rule has two gates (notScoredRate @max and passRate @min), then CompleteExperimentRun (task#8) and GetExperimentRun (task#11) — the response carries ONE check with no metric and no bound, with passed/decisive inverted, and no run.rule.contentHash; task#10 shows the same shape plus verdictReason 'every gate of the rule held' instead of 'all checks passed'.
3. Fixture cloudwatchomni-reported-experiment-run-lifecycle: task#7 (CompleteExperimentRun) and task#8 (GetExperimentRun) show the same collapsed checks and the missing rule.contentHash.
4. Fixture cloudwatchomni-reported-experiment-run-results: task#8 (GetExperimentRun) returns no checks list at all for an ended run; task#11 and task#18 drop the evaluatorAverage gate and report its observed value against the notScoredRate gate.
5. Re-replay the fixture#step bindings in Issue-Trace/Issue-Step and trace_ids to confirm all eight causes.
