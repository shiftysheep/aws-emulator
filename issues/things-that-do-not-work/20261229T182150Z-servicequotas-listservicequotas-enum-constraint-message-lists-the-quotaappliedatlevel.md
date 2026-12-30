Issue-Source: trace-sweep-divergence
Issue-Trace: service-quotas-applied-level-filter-values
Issue-Step: task#2
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: service-quotas-applied-level-filter-values
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: servicequotas|ListServiceQuotas|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Trace-Services: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Commit: a3b0d7804c9527a4667f5822b238baf7e4a59c9b

# servicequotas ListServiceQuotas enum-constraint message lists the QuotaAppliedAtLevel value set in the wrong order

> _Note: this issue was identified against the code base at commit `a3b0d7804c9527a4667f5822b238baf7e4a59c9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListServiceQuotas

## Description
Cause 1 of 1 - the enum value set in the validation message is enumerated in the model's member-declaration order instead of the order AWS publishes in the message.

AWS: a ListServiceQuotas request whose QuotaAppliedAtLevel is not a member of AppliedLevelEnum is refused with HTTP 400 and the standard AWS constraint report. Smithy: ListServiceQuotas.QuotaAppliedAtLevel targets com.amazonaws.servicequotas#AppliedLevelEnum (values ACCOUNT, RESOURCE, ALL); the operation's modeled client errors include IllegalArgumentException (400). The recorded refusal body is $.message = "1 validation error detected: Value at 'quotaAppliedAtLevel' failed to satisfy constraint: Member must satisfy enum value set: [ALL, ACCOUNT, RESOURCE]". Its fixed text is "<n> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [...]"; its variable parts are the error count, the member name taken from the request (quotaAppliedAtLevel) and the bracketed value set - and the value set is rendered in the order AWS publishes, [ALL, ACCOUNT, RESOURCE], which is NOT the model's member order.

Emulator: same status (400) and same sentence, but the bracketed set is rendered "[ACCOUNT, RESOURCE, ALL]" - the AppliedLevelEnum declaration order.

Why: the message is part of the API contract for this error class. A client (or a test suite, or an SDK-level assertion) that matches the refusal text, or a support/diagnostic tool that parses the allowed-value list out of the message, sees a string AWS never emits and either fails to match or reports a different permitted set; the emulator's own validation layer is also the template every other enum refusal is rendered from, so the ordering rule it uses is wrong service-wide.

Fix: the ListServiceQuotas input validation that renders the enum constraint message - the value set must be emitted in the published order for the enum rather than in the model's member order.

Traces: service-quotas-applied-level-filter-values#task#2 (the same cluster also covers task#3 of that fixture, which repeats the refusal for a second invalid value).

An open issue of the same class exists for another service (20261229T163756Z-mailmanager-validation-error-messages-are-emulator-formatted-value.md, which names a wrong value-set order among its causes); it is a different service and does not cover this step.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture service-quotas-applied-level-filter-values, step task#2 (cluster also covers task#3), verdict mismatch, expected_status 400 -> actual_status 400.
$.message: value_mismatch
  expected: "1 validation error detected: Value at 'quotaAppliedAtLevel' failed to satisfy constraint: Member must satisfy enum value set: [ALL, ACCOUNT, RESOURCE]"
  actual:   "1 validation error detected: Value at 'quotaAppliedAtLevel' failed to satisfy constraint: Member must satisfy enum value set: [ACCOUNT, RESOURCE, ALL]"
Smithy: com.amazonaws.servicequotas#AppliedLevelEnum values = [ACCOUNT, RESOURCE, ALL] (the order the emulator emits); ListServiceQuotas errors include IllegalArgumentException (httpError 400).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. POST / with X-Amz-Target: ServiceQuotasV20190624.ListServiceQuotas and body {"ServiceCode":"<any registered code>","QuotaAppliedAtLevel":"<value not in the enum>"}.
3. The response is HTTP 400 with the constraint message, but the bracketed value set reads [ACCOUNT, RESOURCE, ALL] instead of the recorded [ALL, ACCOUNT, RESOURCE].
4. Equivalently, replay fixture service-quotas-applied-level-filter-values steps task#2 and task#3.
