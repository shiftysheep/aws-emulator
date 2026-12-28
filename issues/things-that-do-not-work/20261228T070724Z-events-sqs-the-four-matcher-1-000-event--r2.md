Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent
Issue-Key: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent|run#16|Timeout|with ThreadPoolExecutor(max_workers=12) as pool:
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: fc87b21be7e303ac6c850025cb5b50e37791827f

# events__sqs: the four-matcher 1,000-event custom-bus fanout still reaches no verdict — the four-queue warm-up never confirms inside the run budget

> _Note: this issue was identified against the code base at commit `fc87b21be7e303ac6c850025cb5b50e37791827f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One net-new root cause under the service heading events__sqs. The replay report marked this failing check neither ALREADY FILED nor OWNED by any open issue, so it is filed here.

Related open issues that describe the same scenario but do NOT carry this check's replay key and therefore do not cover it (a fixer closing this issue must re-replay the check id below rather than assume these cover it): 20261204T053205Z-events-sqs-the-1-000-event-custom-bus--r2.md (same fanout scenario, Cause 1 of 1) and 20261208T054620Z-events-sqs-2-causes-the-four-matcher-1.md (Cause 1 of 2). 20261127T115057Z-events-3-causes-the-event-pattern-matcher-drops.md (service heading `events`, Cause 1 of 3: anything-but over-excludes) is the adjacent matcher issue, scoped to the single-operator matrices on the default bus, not to custom-bus fanout. 20261206T102929Z-events-sqs-2-causes-a-rule-target-that.md and 20261130T211353Z-events-sqs-the-empty-string-prefix-suffix-wildcard.md are adjacent custom-bus delivery issues that name neither this check nor this cause.

Cause 1 of 1: a custom event bus carrying four rules, each using a different matcher family over one event shape, never reaches an observable at-least-once / partition verdict — the check is killed at the harness cap (`Error: Check timed out after 60.0s`) before any of its assertions is evaluated.

AWS: the wire surface is modeled (Smithy com.amazonaws.eventbridge#AWSEvents: CreateEventBus; PutRule.Name @required RuleName @length 1..64 @pattern ^[\.\-_A-Za-z0-9]+$, PutRule.EventPattern an opaque string @length 0..4096, error InvalidEventPatternException (client, HTTP 400); PutTargets.Rule and .Targets @required, Targets @length 1..100, output FailedEntryCount @default 0 plus FailedEntries; PutEvents.Entries @required @length min 1 max 10, output FailedEntryCount @default 0 and one Entries element per input entry, each carrying an EventId). The delivery and pattern semantics are recorded/documented behavior only: PutEvents accepts at most 10 entries per call and answers FailedEntryCount 0 with a non-empty EventId per accepted entry; delivery of a matched event to a rule's target is at-least-once with NO ordering guarantee; a rule receives exactly the events its EventPattern selects. Over one event space on one bus, a prefix matcher on a detail string, a numeric-range matcher on a detail number, a detail-type-only matcher and an anything-but matcher on that same detail string each receive every event their own predicate selects (duplicates legal, drops not) and nothing their predicate rejects; the prefix and anything-but matchers on the same field value are exactly complementary, so their supports are disjoint and their union equals the match-everything rule's support. EventBridge reports no error for an event it cannot deliver (FailedEntryCount stays 0), which is why the check establishes liveness by waiting for a message to actually arrive on each of the four queues before reading any later absence as a filter decision.

Emulator: the check produces no verdict at all — it is terminated with `Error: Check timed out after 60.0s`, so none of the per-rule assertions (nothing missing, nothing foreign, total >= expected, the detail-type rule receiving all 1,000, prefix and anything-but disjoint, their union equal to the detail-type rule's support) is ever reached. The check's own budgets are 240 s for the four-queue warm-up, 120 s per drain-to-empty and 300 s for the final drain, every one of them above the harness cap, so the cutoff means the first stage — the warm-up that requires each of the four rules' queues to yield at least one message after publishing one in-prefix and one out-of-prefix tenant event — never converged. Hypothesis: the anything-but leg is the one that cannot confirm, since the emulator's anything-but matcher is independently recorded as over-excluding events AWS matches (issue 20261127T115057Z, Cause 1 of 3); the same evidence equally admits that the custom-bus publish→SQS dispatch is simply too slow for 100 PutEvents batches plus a four-queue drain, i.e. a throughput defect in the custom-bus dispatch path. The replay output reports only the cutoff, not which poll blocked, so both remain hypotheses.

Why: a client fanning one event stream out to per-concern consumers on a custom bus gets silent, unbounded event loss. A matcher that selects nothing switches a consumer off with no error anywhere — PutEvents still answers HTTP 200, FailedEntryCount 0 and an EventId per entry — so a consumer written as the complement of another (process everything except tenant X) stops seeing its traffic while every API call looks successful, and the exactly-complementary partition a client relies on for correctness (no event processed twice, none dropped) does not hold.

Fix: the EventBridge rule-matching and target-dispatch path for a custom bus in the events crate — the `anything-but` and `numeric` operators as they are reached from the custom-bus rule-evaluation path, and the per-rule dispatch to an SQS target when one bus holds several rules, including its throughput under a 1,000-event workload.

Traces: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent.

## Evidence
Replay verdict: [mismatch] events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent — `Error: Check timed out after 60.0s`. No assertion in the check body was reached.

Expected (AWS), in order, on one custom bus with four rules (r1 prefix on detail.tenant, r2 numeric >= on detail.n, r3 detail-type-only, r4 anything-but on detail.tenant), each with its own SQS target:
  1. PutTargets answers FailedEntryCount 0 for each rule.
  2. Warm-up: publishing one event whose tenant is inside the prefix and one whose tenant is outside it causes at least one message to arrive on each of the four queues (r1 and r4 are complementary, so no single event can reach all four); each queue then drains to two consecutive empty ReceiveMessage calls.
  3. 1,000 events published in 100 PutEvents batches of 10, every batch answering FailedEntryCount 0, len(Entries) == len(batch), and a non-empty EventId per entry.
  4. Per rule, by multiset support: nothing expected missing, nothing the pattern rejects present, total received >= number expected (at-least-once permits more, never fewer); with 1,000 events over 20 tenants the four supports are 50 (prefix), 500 (numeric >= half), 1,000 (detail-type) and 950 (anything-but).
  5. The prefix rule's support and the anything-but rule's support are disjoint and their union is exactly the detail-type rule's support.

Actual (emulator): terminated at the 60 s harness cap with none of 1-5 observed. Because stage 2's own budgets (240 s warm-up, 120 s per drain-to-empty) exceed the cap, stage 2 is where the run stalls: at least one of the four queues never proves it received a warm-up message.

Corroborating already-filed evidence that the anything-but leg is the one that cannot confirm: `AssertionError: matching events never arrived: ['c15', 'c16', 'c17', 'c19', 'c2', 'c3', 'c4', 'c5', 'c7']` from events.anything-but-excludes-only-values-of-its-operand-type (issue 20261127T115057Z-events-3-causes-the-event-pattern-matcher-drops.md).

## Steps to Reproduce
1. events.CreateEventBus(Name=<bus>).
2. Create four SQS queues; on each set a Policy allowing Principal {"Service":"events.amazonaws.com"} sqs:SendMessage on that queue's ARN with Condition ArnLike aws:SourceArn = arn:aws:events:<region>:<account>:rule/<bus>/*.
3. events.PutRule four times with EventBusName=<bus>, State=ENABLED over the event shape {"detail":{"tenant":...,"n":...,"id":...}}: r1 {"source":[S],"detail":{"tenant":[{"prefix":"t-000"}]}}; r2 {"source":[S],"detail":{"n":[{"numeric":[">=",500]}]}}; r3 {"source":[S],"detail-type":[DT]}; r4 {"source":[S],"detail":{"tenant":[{"anything-but":["t-000"]}]}}. events.PutTargets each rule to its own queue and assert FailedEntryCount 0.
4. Warm-up: repeatedly PutEvents two entries on <bus>, one with Detail tenant "t-000" and one with tenant "t-001", polling all four queues with ReceiveMessage(WaitTimeSeconds=2) until each has yielded at least one message. Observe that not all four queues ever yield one — this is where the run blocks (expected: all four confirm, then each drains to two consecutive empty receives).
5. Then PutEvents 1,000 entries in batches of 10 with Detail {"tenant":"t-<i mod 20, 3 digits>","n":i,"id":"<bus>-<i:04d>"}; every batch must answer FailedEntryCount 0 with 10 Entries each carrying an EventId.
6. Drain all four queues and compare the set of received detail.id values per rule against the prefix/numeric/detail-type/anything-but expectations of 50/500/1000/950; then assert r1 and r4 are disjoint and their union equals r3's support.
