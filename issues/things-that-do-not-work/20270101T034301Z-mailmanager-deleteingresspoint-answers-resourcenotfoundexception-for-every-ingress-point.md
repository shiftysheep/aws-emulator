Issue-Source: trace-sweep-divergence
Issue-Trace: mailmanager-ingress-point-id-length-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mailmanager-ingress-point-id-length-bounds
Issue-Shape-Id: com.amazonaws.mailmanager#MailManagerSvc
Issue-Key: mailmanager|DeleteIngressPoint|2xx->4xx|$
Issue-Key: mailmanager|DeleteIngressPoint|2xx->4xx|status
Issue-Key: mailmanager|DeleteIngressPoint|4xx->4xx|$.Message
Issue-Key: mailmanager|DeleteIngressPoint|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.mailmanager#MailManagerSvc
Issue-Trace-Services: com.amazonaws.mailmanager#MailManagerSvc
Issue-Commit: 0e04473c82f6bfa0d676f533458ee411001b66f8

# mailmanager DeleteIngressPoint answers ResourceNotFoundException for every ingress-point id, whether malformed or merely absent

> _Note: this issue was identified against the code base at commit `0e04473c82f6bfa0d676f533458ee411001b66f8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteIngressPoint

## Description
DeleteIngressPoint in the Mail Manager emulator resolves the requested IngressPointId against stored state and, on a miss, always answers the same ResourceNotFoundException. AWS instead splits that input space in two: an id that does not satisfy the service's resource-id form is refused as a ValidationException, while an id that IS well formed but names nothing is a successful no-op (the operation is modelled @idempotent). The emulator collapses both onto one wrong answer. Two causes. A fixer must close BOTH before submitting.

Cause 1 of 2: deleting a well-formed ingress-point id that names no resource fails instead of succeeding.
AWS: DeleteIngressPoint is an idempotent delete — a syntactically valid IngressPointId that resolves to no stored ingress point returns HTTP 200 with an empty body (DeleteIngressPointResponse has no members), not an error. Smithy: DeleteIngressPoint is marked `idempotent`, input IngressPointId is required with @length min 1 / max 100, output shape DeleteIngressPointResponse is empty; ResourceNotFoundException IS modelled on the operation but the recording shows it is not raised for an absent id on the delete path. Recorded behavior: status 200, empty JSON body, for an id at the upper end of the accepted id form that was never created.
Emulator: answers HTTP 400 with {"__type": "ResourceNotFoundException", "Message": "Resource <<ingressPointId>> does not exist"} — fixed text `Resource <` / `> does not exist`, the id interpolated from the request.
Why: an idempotent delete is what every teardown and retry path relies on. A client that retries DeleteIngressPoint after a successful delete, or tears down a stack whose endpoint is already gone, gets a hard 400 where AWS returns success, so cleanup loops abort and CloudFormation-style deletes strand the rest of their resources. It also leaks existence information that AWS deliberately does not report on this path.
Fix: the lookup-and-refuse branch of the DeleteIngressPoint handler in services/service-com-amazonaws-mailmanager-mailmanagersvc/src/ops/delete_ingress_point.rs — a state miss on a well-formed id must fall through to the empty 200 response instead of constructing ResourceNotFoundException.
Traces: mailmanager-ingress-point-id-length-bounds#task#1 (and #task#3, same cluster).

Cause 2 of 2: a malformed ingress-point id is refused as ResourceNotFoundException instead of ValidationException.
AWS: an IngressPointId that does not satisfy the service's resource-id form is rejected by request validation BEFORE any lookup, with HTTP 400 and {"__type": "com.amazon.pancetta#ValidationException", "Message": "Invalid resource id"} — the whole message is fixed text for this error class, carrying no request value. Smithy: com.amazonaws.mailmanager#ValidationException, errorKind client, httpError 400, bound to DeleteIngressPoint; IngressPointId @length min 1 max 100 (the id-form rule itself is recorded behavior only — the model states only the length bound, so the malformed-id refusal is grounded in the recording).
Emulator: answers HTTP 400 but with the wrong error shape and message — {"__type": "ResourceNotFoundException", "Message": "Resource <<id>> does not exist"}. Both the `__type` (a bare `ResourceNotFoundException`, not the namespaced `com.amazon.pancetta#ValidationException` the wire carries) and the message text diverge; the emulator's message interpolates the offending id where AWS's is a constant string.
Why: the error code is the thing clients branch on. A client that distinguishes "you sent me garbage" (ValidationException — never retry, surface to the caller) from "it isn't there" (ResourceNotFoundException — treat as already-deleted) takes the wrong branch on every malformed id, and SDK error-type matching on ValidationException never fires because the code is wrong and unqualified.
Fix: input validation for DeleteIngressPoint in services/service-com-amazonaws-mailmanager-mailmanagersvc/src/ops/delete_ingress_point.rs (and the shared ingress-point id validator it should call) — reject an ill-formed IngressPointId with ValidationException ahead of the state lookup, and emit the namespaced __type.
Traces: mailmanager-ingress-point-id-length-bounds#task#6.

Related but not the same defect: open issue 20261229T163756Z-mailmanager-mutations-do-not-reach-stored-state-update.md (Cause 4) covers DeleteIngressPoint failing to REMOVE an existing ingress point. These two causes are about the answers DeleteIngressPoint gives for ids it cannot resolve, on steps that issue carries no replay key for, so they are filed here.

## Evidence
Cause 1 — DeleteIngressPoint with a well-formed but never-created ingress-point id (recorded: 'inp-00000000000000000000000000'):
  expected: status 200, body {}
  actual:   status 400, body {"__type": "ResourceNotFoundException", "Message": "Resource <inp-00000000000000000000000000> does not exist"}
  (replay detail: "status: expected 200, got 400 / $: value_mismatch (expected {}, got {'__type': 'ResourceNotFoundException', 'Message': 'Resource <inp-00000000000000000000000000> does not exist'})"). The id string itself is a per-fixture value; the requirement is that any id of the accepted form that names nothing yields the empty 200.

Cause 2 — DeleteIngressPoint with a malformed ingress-point id (recorded: 'x'):
  expected: status 400, $.__type = 'com.amazon.pancetta#ValidationException', $.Message = 'Invalid resource id' (entirely fixed text)
  actual:   status 400, $.__type = 'ResourceNotFoundException', $.Message = 'Resource <x> does not exist'
  (replay detail: "$.__type: value_mismatch (expected 'com.amazon.pancetta#ValidationException', got 'ResourceNotFoundException') / $.Message: value_mismatch (expected 'Invalid resource id', got 'Resource <x> does not exist')"). 'x' is the fixture's malformed value; the fixed text of the required message is the full string 'Invalid resource id'.

Both clusters come from fixture mailmanager-ingress-point-id-length-bounds in trace set simparity-wire-aws-v1; neither carries a stub_path or an owning issue in the replay report.

## Steps to Reproduce
1. Build and boot the emulator from this checkout; point a botocore `mailmanager` client at its data listener.
2. Cause 1: call delete_ingress_point(IngressPointId='inp-00000000000000000000000000') without creating anything — AWS answers 200 with an empty body; the emulator answers 400 ResourceNotFoundException. Equivalently: create an ingress point, delete it, then delete it again — the second delete must also succeed.
3. Cause 2: call delete_ingress_point(IngressPointId='x') — AWS answers 400 com.amazon.pancetta#ValidationException with Message 'Invalid resource id'; the emulator answers 400 ResourceNotFoundException with 'Resource <x> does not exist'.
4. Re-replay mailmanager-ingress-point-id-length-bounds#task#1 (with #task#3) and #task#6 to confirm both causes are closed.
