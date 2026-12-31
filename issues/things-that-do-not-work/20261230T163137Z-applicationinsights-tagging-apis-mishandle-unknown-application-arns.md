Issue-Source: trace-sweep-divergence
Issue-Trace: application-insights-tag-resource-errors
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: application-insights-tag-resource-errors
Issue-Shape-Id: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Key: applicationinsights|TagResource|4xx->4xx|$.Message
Issue-Key: applicationinsights|ListTagsForResource|2xx->4xx|$.Tags
Issue-Key: applicationinsights|ListTagsForResource|2xx->4xx|status
Issue-Key: applicationinsights|UntagResource|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Trace-Services: com.amazonaws.applicationinsights#EC2WindowsBarleyService
Issue-Commit: bde679c7d453c29d68ae1074651a194ac54c6d24

# applicationinsights tagging APIs mishandle unknown application ARNs

> _Note: this issue was identified against the code base at commit `bde679c7d453c29d68ae1074651a194ac54c6d24`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
The emulator's Application Insights resource-tagging operations all diverge from AWS when the ResourceARN names an application that does not exist in the account: two of them return the wrong ResourceNotFoundException message text, and one returns an error where AWS returns a successful empty result. The three causes share a single root: the tagging handlers resolve the application themselves and raise a locally-worded "not found" error instead of using the service's modelled ResourceNotFoundException wording (and, for the read path, instead of AWS's documented tolerance of an unknown ARN). There are 3 causes in this bundle; all 3 must be fixed before this issue is closed.

Cause 1 of 3 — TagResource: ResourceNotFoundException message text (fixture application-insights-tag-resource-errors, step task#1).
AWS: Smithy: TagResource errors include ResourceNotFoundException (com.amazonaws.applicationinsights#ResourceNotFoundException, member Message: ErrorMsg, doc "The resource does not exist in the customer account."). The recording shows AWS answering a TagResource for an application ARN that was never created with HTTP 400 and the JSON body member `Message` set to the fixed text "The resource you are looking for does not exist." — that whole sentence is fixed text for this error class, with no variable part: AWS does NOT interpolate the ARN, the application name or the resource type into it. (The model declares httpError 404 for this error; the recorded response is 400, and the recording governs the status, which the emulator already matches.)
Emulator: returns the same HTTP 400 and the same error code, but `$.Message` is "Application does not exist" — different wording, and it also narrows the error to the "Application" resource type rather than the generic resource wording AWS uses.
Why: clients and SDK-based tooling that branch on, log, or assert the ResourceNotFoundException message (error-message matching is common for tagging failures, which SDKs surface as the exception's message string) see text that never occurs on AWS; message-equality assertions in customer test suites and in retry/classification layers keyed on the sentence fail against the emulator while passing against AWS.
Fix: the applicationinsights TagResource handler's resource-resolution error path — the construction of ResourceNotFoundException's `Message` must use the service's fixed wording rather than a handler-local string.
Traces: application-insights-tag-resource-errors#task#1.

Cause 2 of 3 — ListTagsForResource: unknown ARN must return 200 with an empty tag list (fixture application-insights-tag-resource-errors, step task#2).
AWS: Smithy: ListTagsForResource input ResourceARN (required, @length 1..1011, @pattern ^arn:aws(-\\w+)*:[\\w\\d-]+:([\\w\\d-]*)?:[\\w\\d_-]*([:/].+)*$), output member Tags: TagList (@length 0..200). Recorded behavior: for a syntactically valid ARN naming an application that does not exist, AWS answers HTTP 200 with `Tags` present and empty (`[]`) — it does not raise ResourceNotFoundException on the read path even though that error is modelled. The output member is always serialized, empty list included.
Emulator: answers HTTP 400 with an error body; `$.Tags` is absent entirely (expected `[]`, got none).
Why: a client enumerating tags across a set of ARNs (the normal pattern for tag reconciliation and for cost/ownership sweeps) gets a hard failure for every ARN that no longer resolves, where on AWS the call succeeds with no tags. Code that treats "no tags" as the empty list now has to catch an exception that AWS never throws, and bulk tag reads abort part-way.
Fix: the applicationinsights ListTagsForResource handler — remove the existence precondition on the read path and serialize an empty `Tags` list for an unknown-but-well-formed ARN.
Traces: application-insights-tag-resource-errors#task#2.

Cause 3 of 3 — UntagResource: ResourceNotFoundException message text (fixture application-insights-tag-resource-errors, step task#3).
AWS: Smithy: UntagResource errors include ResourceNotFoundException (member Message: ErrorMsg). Recorded behavior: UntagResource against an application ARN that does not exist answers HTTP 400 with `Message` = "The resource you are looking for does not exist." — again entirely fixed text for this error class, with no request- or state-derived substitution.
Emulator: HTTP 400 with the matching error code but `$.Message` = "Application does not exist".
Why: same client impact as Cause 1 — the untag path is the one most often driven in a cleanup loop that distinguishes "already gone" from "real failure" by inspecting the exception message, and that discrimination silently stops working.
Fix: the applicationinsights UntagResource handler's resource-resolution error path; this and Cause 1 should share one ResourceNotFoundException constructor so the wording cannot drift per operation.
Traces: application-insights-tag-resource-errors#task#3.

Related but distinct: the two open issues 20261229T120035Z-applicationinsights-validationexception-messages-echo-the-rejected-value-and.md and 20261229T120035Z-applicationinsights-applicationinfo-omits-the-application-status-problem-counters.md cover ValidationException wording and DescribeApplication/CreateApplication ApplicationInfo field coverage respectively; neither covers the ResourceNotFoundException wording or the ListTagsForResource success shape reported here.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture application-insights-tag-resource-errors (all three steps against an application ARN that was never created):

Cause 1 — step task#1, TagResource, status 400 expected and 400 actual:
  $.Message: expected "The resource you are looking for does not exist."
                got "Application does not exist"
  (fixed text in AWS's message: the entire sentence; variable parts: none.)

Cause 2 — step task#2, ListTagsForResource:
  status: expected 200, got 400
  $.Tags: missing (expected [], got None)

Cause 3 — step task#3, UntagResource, status 400 expected and 400 actual:
  $.Message: expected "The resource you are looking for does not exist."
                got "Application does not exist"
  (fixed text: the entire sentence; variable parts: none.)

Model evidence (services/service-com-amazonaws-applicationinsights-ec2windowsbarleyservice/smithy-model/com-amazonaws-applicationinsights-ec2windowsbarleyservice.json): ResourceNotFoundException { Message: ErrorMsg }, doc "The resource does not exist in the customer account."; ListTagsForResourceResponse.Tags: TagList @length 0..200; TagResource/UntagResource/ListTagsForResource each bind ResourceNotFoundException and ValidationException.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture application-insights-tag-resource-errors, which drives all three steps against an Application Insights application ARN that was never created:
   a. step task#1 — TagResource{ResourceARN: <ARN of a non-existent application>, Tags: [...]}: emulator answers 400 with $.Message "Application does not exist"; AWS answers 400 with $.Message "The resource you are looking for does not exist."
   b. step task#2 — ListTagsForResource{ResourceARN: <same ARN>}: emulator answers 400 with no $.Tags; AWS answers 200 with $.Tags = [].
   c. step task#3 — UntagResource{ResourceARN: <same ARN>, TagKeys: [...]}: emulator answers 400 with $.Message "Application does not exist"; AWS answers 400 with $.Message "The resource you are looking for does not exist."
3. Each of the three steps is reported as a mismatch cluster; re-replay all three to confirm the fix.
