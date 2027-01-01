Issue-Source: trace-sweep-divergence
Issue-Trace: networkflowmonitor-update-scope-resources-to-add-count-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkflowmonitor-update-scope-resources-to-add-count-bounds
Issue-Shape-Id: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Key: networkflowmonitor|UpdateScope|4xx->4xx|$.message
Issue-Related: 20261229T124555Z-networkflowmonitor-query-and-scope-handles-are-resolved-against.md
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Trace-Services: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 01694057e1812fd4d9ab46284594fadb73db20bf

# UpdateScope reports a missing scope as 400 ValidationException with an ARN-form message instead of 404 ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `01694057e1812fd4d9ab46284594fadb73db20bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateScope

## Description
Cause 1 of 1: UpdateScope against a well-formed scopeId that resolves to no scope is refused as a malformed input rather than as an absent resource, so the HTTP status, the modelled error class AND the message sentence all diverge from AWS.

AWS: Smithy (com.amazonaws.networkflowmonitor#NetworkFlowMonitor): UpdateScope PATCH /scopes/{scopeId}; input member scopeId targets ScopeId with @httpLabel and @required; the operation's modelled errors include ResourceNotFoundException (httpError 404) and ValidationException (httpError 400). AWS validates the scopeId's FORM first and, for a syntactically acceptable id that names no scope, reports absence: recorded refusal is HTTP 404 with x-amzn-errortype ResourceNotFoundException and the message "There's no scope with ARN: [<scopeArn>]". The fixed text of that message is "There's no scope with ARN: [" ... "]"; the single variable part is the scope ARN the service derives from the requested scope id (partition, region, account and scope/<scopeId> all come from the request and the emulator's own identity, never from one recording). The recorded run's ARN arn:aws:networkflowmonitor:us-west-2:000000000000:scope/sim2real-probe-nfm-noscope-3e335f11 is one filling of that template, not part of the requirement.

Emulator: answers HTTP 400 with x-amzn-errortype ValidationException and the message "The provided Scope ARN is not valid" — a complaint about the handle's syntax for a handle whose syntax is fine. It never reaches an absence report, i.e. the scope-id handling refuses on a store lookup miss by reusing the malformed-ARN validation path.

Why: ValidationException is a non-retryable client fault that tells a caller its request is malformed, while ResourceNotFoundException tells it the scope is gone. A client updating a scope that was deleted concurrently is told to fix an ARN that has nothing wrong with it, so it cannot take the only correct branch (stop updating / re-create the scope); error-class-driven retry and alarm logic keyed on ResourceNotFoundException never fires, and a 4xx-class switch on 400 vs 404 goes the wrong way.

Fix: the UpdateScope handler's scopeId resolution — it must separate the two decisions: reject only a scopeId that violates the ScopeId form with 400 ValidationException, and report a well-formed id that resolves to nothing with 404 ResourceNotFoundException carrying AWS's "There's no scope with ARN: [<scopeArn>]" sentence built from the requested id.

Related but NOT covering this: the open issue "networkflowmonitor query and scope handles are resolved against the store before being validated..." (20261229T124555Z-networkflowmonitor-query-and-scope-handles-are-resolved-against.md) discusses this UpdateScope path, but its replay keys cover only the UpdateScope status and x-amzn-errortype divergences and NOT the $.message divergence, so the replay report leaves this cluster unowned; the message requirement above is filed here.

Traces: networkflowmonitor-update-scope-resources-to-add-count-bounds#task#2 (cluster also covers task#3).

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture networkflowmonitor-update-scope-resources-to-add-count-bounds, step task#2 (UpdateScope), cluster key service=networkflowmonitor|UpdateScope|status=404->400|keys=$.message,$headers.x-amzn-errortype,status, affected steps task#2 and task#3:

- status: expected 404, got 400
- $.message: expected "There's no scope with ARN: [arn:aws:networkflowmonitor:<region>:<account>:scope/<scopeId>]", got 'The provided Scope ARN is not valid'
- $headers.x-amzn-errortype: expected the modelled ResourceNotFoundException, got 'ValidationException'

The region, account and scope id in the recorded ARN are this run's values; the requirement is the 404 status, the ResourceNotFoundException error class, and the message template whose fixed text is "There's no scope with ARN: [" + <scope ARN derived from the requested scopeId> + "]".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Send PATCH /scopes/{scopeId} (UpdateScope) with a well-formed scope id that no CreateScope has minted, e.g. with resourcesToAdd carrying one target resource.
3. Observe the response: the emulator answers HTTP 400, x-amzn-errortype ValidationException, body message 'The provided Scope ARN is not valid'.
4. Expected: HTTP 404, x-amzn-errortype ResourceNotFoundException, body message "There's no scope with ARN: [<scope ARN derived from the requested scopeId>]".
5. Assert all three of status, x-amzn-errortype and the message sentence.
