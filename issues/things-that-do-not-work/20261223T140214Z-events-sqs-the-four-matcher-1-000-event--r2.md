Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent
Issue-Key: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent|run#16|Timeout|with ThreadPoolExecutor(max_workers=12) as pool:
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 7df593c5322a6d0f55672174b42a18872c428a81

# events__sqs: the four-matcher 1,000-event custom-bus fanout still reaches no verdict — the all-four-queue warm-up never converges, so at-least-once delivery, pattern partitioning and order-independence are all unobservable

> _Note: this issue was identified against the code base at commit `7df593c5322a6d0f55672174b42a18872c428a81`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One net-new root cause under the service heading events__sqs. The replay report marked this check neither ALREADY FILED nor OWNED by any open issue, so no filed issue carries its replay key.

Open issues that describe the same scenario but do NOT carry this check's replay key, and therefore do not cover it: 20261208T054620Z-events-sqs-2-causes-the-four-matcher-1.md (its Issue-Key for this check is bound to a different failure site, `run#16|Timeout|observed = ...`, whereas this run is cut off before any frame is reached), 20261204T053205Z-events-sqs-the-1-000-event-custom-bus--r2.md and 20261130T211353Z-events-sqs-the-empty-string-prefix-suffix-wildcard.md. The resolved issue 20261212T025642Z-events-sqs-the-four-matcher-1-000-event.md claimed this scenario fixed; it is not fixed — a resolved issue never covers a live failure, and the scenario still never converges. A fixer should re-replay the check id below rather than assume any of those cover it.

Cause 1 of 1: a single custom event bus carrying four rules, each exercising a different matcher kind over one event shape, never reaches an observable fanout verdict — the run is killed at the harness cap with not one of its delivery assertions reached.

AWS: the wire surface is modeled (Smithy eventbridge: CreateEventBus; PutRule.Name @length 1..64 @pattern ^[\.\-_A-Za-z0-9]+$, PutRule.EventPattern @length 0..4096, errors InvalidEventPatternException/ResourceNotFoundException (client, HTTP 400); PutTargets.Targets @length 1..100, output FailedEntryCount default 0 with FailedEntries; PutEvents.Entries required @length min 1 max 10, output FailedEntryCount default 0 plus one Entries[].EventId per accepted entry, only modeled error InternalException (server, HTTP 500)). The delivery semantics themselves are recorded/documented behavior only: PutEvents takes at most 10 entries per call and answers HTTP 200 with FailedEntryCount 0 and a non-empty EventId for every accepted entry; delivery from a rule to its target is at-least-once with NO ordering guarantee; and a rule receives exactly the set of events its EventPattern selects — nothing it selects is dropped, nothing it rejects is delivered. Over one workload on one bus, a prefix matcher on a detail string field, a numeric-range matcher on a detail number field, a detail-type matcher and an anything-but matcher on that same detail string field must each receive every event its own predicate selects (duplicates are legal, drops are not), and the prefix and anything-but rules over the same field value must partition the event space exactly: their delivered supports are disjoint and their union equals the match-everything rule's support.

Emulator: the check is terminated at the harness budget — `Error: Check timed out after 60.0s` — with no assertion in the check body reached and no exception raised from emulator code. The check's own internal budgets for its first stage are far larger than the cutoff (240 s for the four-queue warm-up, 120 s per queue to drain to two consecutive empty ReceiveMessage calls, 300 s for the final drain), so the cutoff means the warm-up stage never converged. That warm-up publishes throwaway entries for two values of the detail field — one inside and one outside the prefix/anything-but split, which between them must reach all four rules — and loops until each of the four queues has proven it received at least one message. Hypothesis (the replay output reports only the cutoff, not which poll blocked): at least one of the four rules never delivers to its SQS target, most plausibly the anything-but or the numeric-range matcher, the two matchers this scenario uniquely exercises on a custom bus; alternatively the custom-bus PutEvents→rule→SQS dispatch latency is too high for the warm-up's observable condition to become true inside the run budget.

Why: a client fanning one bus out to several consumers with different matcher kinds cannot establish, against this emulator, that each consumer sees exactly its own slice. A matcher that silently selects nothing switches a whole consumer off with no error whatsoever — PutEvents still answers 200 / FailedEntryCount 0 with EventIds for every entry — so a topology that drops an entire class of events, or a complementary rule pair that stops partitioning and instead double-delivers, ships undetected.

Fix: the EventBridge custom-bus rule-matching and target-dispatch path — the pattern matchers (prefix on a detail string, numeric range on a detail number, detail-type, anything-but) and the per-rule dispatch to an SQS target when one bus holds several rules, including the dispatch latency that makes a delivery observable within a bounded poll.

Traces: events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent.

## Evidence
Replay verdict: [mismatch] events__sqs.custom-bus-fanout-is-at-least-once-and-order-independent — `Error: Check timed out after 60.0s`. No assertion in the check body was reached; no emulator exception was surfaced.

Expected (AWS), in order, on one custom bus holding four rules over the event shape {"detail":{"tenant":<string>,"n":<number>,"id":<string>}} — r1 prefix on detail.tenant, r2 numeric >= on detail.n, r3 detail-type match-everything, r4 anything-but on detail.tenant — each with its own SQS target:
  1. a warm-up publish of two entries (one tenant inside the prefix split, one outside) causes ALL FOUR queues to receive at least one message, after which each queue drains to two consecutive empty ReceiveMessage calls;
  2. the workload published in PutEvents batches of 10, every batch answering HTTP 200 with FailedEntryCount 0, len(Entries) == len(batch) and a non-empty EventId for each entry;
  3. per rule: nothing its predicate selects is missing, nothing its predicate rejects is present, and total messages received >= number of events expected (at-least-once permits more, never fewer);
  4. r3's support covers every published event; r1's and r4's supports are disjoint and their union equals r3's support.

Actual (emulator): the run is cut off at the 60 s harness cap with none of 1–4 observed. Because the check's own stage-1 budgets are 240 s (warm-up) and 120 s per queue (drain-to-empty), the cutoff localizes the failure to stage 1: the warm-up never reached the state in which all four queues had each received a message, i.e. at least one of the four matchers/targets never delivered on the custom bus (or delivered too late to be observable).

## Steps to Reproduce
1. events.CreateEventBus(Name=<bus>).
2. Create four SQS queues. On each, SetQueueAttributes with a Policy allowing Principal {"Service":"events.amazonaws.com"} action sqs:SendMessage on that queue's ARN, conditioned ArnLike on arn:aws:events:<region>:<account>:rule/<bus>/*.
3. events.PutRule on <bus> four times over the event shape {"detail":{"tenant":...,"n":...,"id":...}}:
   r1 {"source":[S],"detail":{"tenant":[{"prefix":"t-000"}]}}
   r2 {"source":[S],"detail":{"n":[{"numeric":[">=",500]}]}}
   r3 {"source":[S],"detail-type":[DT]}
   r4 {"source":[S],"detail":{"tenant":[{"anything-but":["t-000"]}]}}
   then events.PutTargets each to its own queue; assert FailedEntryCount 0.
4. events.PutEvents two throwaway entries on <bus> (tenant "t-000" and tenant "t-001", both with n=999), then ReceiveMessage (MaxNumberOfMessages=10, WaitTimeSeconds=2) on all four queues, repeating the publish until every queue has received at least one message. OBSERVE: at least one queue never receives anything — expected all four, since r1 (prefix t-000) and r4 (anything-but t-000) are complementary and the two tenants together reach every rule. This is where the run blocks and is killed at the harness cap.
5. (Unreached) Publish 1,000 events in PutEvents batches of 10 (tenant = f"t-{i % 20:03d}", n = i, id = unique per event), then drain all four queues: expect per rule no missing and no foreign ids, total >= expected, r3's support = all 1,000 ids, r1 ∩ r4 = ∅ and r1 ∪ r4 = r3's support.
