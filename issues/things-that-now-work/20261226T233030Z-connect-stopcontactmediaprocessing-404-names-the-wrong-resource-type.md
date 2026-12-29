Issue-Source: trace-sweep-divergence
Issue-Trace: stop-media-processing-empty-mistyped-and-malformed-ids
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: stop-media-processing-empty-mistyped-and-malformed-ids
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|StopContactMediaProcessing|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 483cd76242cf605c28fbe74d44994b12506dc36d

# connect: StopContactMediaProcessing 404 names the wrong resource type for an unknown instance

> _Note: this issue was identified against the code base at commit `483cd76242cf605c28fbe74d44994b12506dc36d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopContactMediaProcessing

## Description
One cause in the connect crate: StopContactMediaProcessing resolves its two path-less body identifiers in the wrong order, so a request whose InstanceId does not exist is refused as a missing CONTACT instead of a missing InstanceId.

Cause 1 of 1 - the not-found refusal reports resource type CONTACT when it is the instance that cannot be resolved.
AWS: Smithy (services/service-com-amazonaws-connect-amazonconnectservice): StopContactMediaProcessing -> POST /contact/stop-contact-media-processing, input members InstanceId (@length 1..100) and ContactId (@length 1..256); modeled client errors are AccessDeniedException(403), InvalidParameterException(400), InvalidRequestException(400), LimitExceededException(429) and ResourceNotFoundException(@httpError 404). AWS validates the containing instance before it looks up the contact inside it, so when the InstanceId does not name an existing Connect instance the refusal is HTTP 404 ResourceNotFoundException with Message 'Resource not found of Type: InstanceId'. In that message the fixed text is 'Resource not found of Type: ' and the single variable part is the name of the identifier that failed to resolve, taken from the request - here the input member InstanceId; the contact is never reached, so CONTACT is never the answer for this input.
Emulator: the status (404) and the error type are right, but Message is 'Resource not found of Type: CONTACT' - it reports the inner resource as missing even though the outer one, the instance, is what could not be resolved, i.e. the handler looks the contact up first (or unconditionally) and labels every miss with the contact resource kind.
Why: the resource-type token in the message is the only thing that tells a caller WHICH identifier was wrong. A client handed 'CONTACT' retries or re-resolves the contact id - which is valid - and never corrects the instance id it actually got wrong, so the call fails forever; log and assertion matching against AWS also breaks on the differing text.
Fix: the connect crate's StopContactMediaProcessing handler - resolve and refuse on InstanceId before looking up the contact, and have the shared Connect not-found message builder interpolate the identifier that actually failed to resolve rather than a constant resource kind.
Traces: stop-media-processing-empty-mistyped-and-malformed-ids#task#3.

Related but NOT covering this: open issue 20261210T023047Z-connect-input-constraint-and-not-found-refusals-carry.md bundles three other connect refusal-wording causes (UpdateQueueMaxContacts, SearchQueues, DescribeQueue) from a different fixture; it does not carry this fixture/step or this operation.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture stop-media-processing-empty-mistyped-and-malformed-ids, step task#3, service=connect, operation StopContactMediaProcessing - verdict mismatch, expected status 404, actual status 404:

  $.Message: value_mismatch
    expected 'Resource not found of Type: InstanceId'
    got      'Resource not found of Type: CONTACT'

Fixed text of the message: 'Resource not found of Type: '. Variable part: the identifier/resource kind that failed to resolve, taken from the request - 'InstanceId' for an unresolvable instance. Status (404) and error type match; only the resource-type token diverges.

## Steps to Reproduce
1. Boot the emulator and bring up the connect service.
2. Call StopContactMediaProcessing with an InstanceId that names no existing Connect instance and any syntactically valid ContactId (POST /contact/stop-contact-media-processing with body {"InstanceId": "<nonexistent instance id>", "ContactId": "<any 1..256 char id>"}).
3. Expect HTTP 404 ResourceNotFoundException with Message 'Resource not found of Type: InstanceId'.
4. Observe HTTP 404 with Message 'Resource not found of Type: CONTACT' - the inner resource kind, although the instance is what could not be resolved.
