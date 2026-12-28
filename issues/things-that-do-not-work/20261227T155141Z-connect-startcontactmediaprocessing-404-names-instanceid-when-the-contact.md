Issue-Source: trace-sweep-divergence
Issue-Trace: connect-contact-media-processing-start-refusals
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connect-contact-media-processing-start-refusals connect-start-contact-media-processing-failure-mode-first connect-start-contact-media-processing-unresolved-type-by-identifier-form start-contact-media-processing-request-refusals
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|StartContactMediaProcessing|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 3f8859bc68d1cba372f8f31cedb5d9c8566159d7

# connect: StartContactMediaProcessing 404 names InstanceId when the contact is what cannot be resolved

> _Note: this issue was identified against the code base at commit `3f8859bc68d1cba372f8f31cedb5d9c8566159d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartContactMediaProcessing

## Description
One cause in the connect crate: StartContactMediaProcessing's not-found refusal labels every miss with the OUTER identifier (InstanceId), so a request whose instance resolves but whose ContactId names no contact is refused as a missing InstanceId instead of a missing CONTACT.

Cause 1 of 1 - the 404 ResourceNotFoundException reports resource type 'InstanceId' when it is the contact inside a resolvable instance that cannot be found.
AWS: Smithy (services/service-com-amazonaws-connect-amazonconnectservice): StartContactMediaProcessing -> POST /contact/start-contact-media-processing, input members InstanceId (@length 1..100), ContactId (@length 1..256), ProcessorArn (ARN) and FailureMode (enum ContactMediaProcessingFailureMode); modeled client errors are AccessDeniedException(403), InvalidParameterException(400), InvalidRequestException(400), LimitExceededException(429), ServiceQuotaExceededException(402) and ResourceNotFoundException(@httpError 404). AWS resolves the containing instance first and only then the contact inside it, so once the InstanceId names an existing Connect instance and the ContactId does not name a contact in it, the refusal is HTTP 404 ResourceNotFoundException with Message 'Resource not found of Type: CONTACT'. In that message the fixed text is 'Resource not found of Type: ' and the single variable part is the token naming WHICH resource failed to resolve, taken from the request and the emulator's state - the input member name 'InstanceId' when the instance is unresolvable, the resource kind 'CONTACT' when the instance resolved and the contact did not. The same rule governs the sibling StopContactMediaProcessing.
Emulator: the status (404) and the error type are right, but Message is 'Resource not found of Type: InstanceId' for every miss on this operation, including the recorded cases where the instance resolves and only the contact is absent - i.e. the handler short-circuits on (or unconditionally labels with) the instance identifier and never reaches the contact-lookup branch of the message builder. Replay reports $.Message value_mismatch (expected 'Resource not found of Type: CONTACT', got 'Resource not found of Type: InstanceId') on 7 recorded steps across 4 fixtures, including the identifier-form variants that exist precisely to vary which of the two identifiers is unresolvable.
Why: the resource-type token is the only thing in the refusal that tells a caller WHICH identifier was wrong. A client handed 'InstanceId' re-resolves or re-creates the Connect instance - which is valid and present - and never corrects the contact id it actually got wrong, so the call never succeeds; retry/branching logic keyed on that token, and log or assertion matching against AWS, both break on the differing text.
Fix: the connect crate's StartContactMediaProcessing handler and the shared Connect not-found message builder - look the instance up first and refuse with 'InstanceId' only when THAT lookup fails, then look the contact up and refuse with 'CONTACT', rather than interpolating a constant identifier.
Traces: connect-contact-media-processing-start-refusals#task#4 (representative), plus connect-start-contact-media-processing-failure-mode-first#task#3, connect-start-contact-media-processing-unresolved-type-by-identifier-form#task#1, #task#2, #task#3, #task#6 and start-contact-media-processing-request-refusals#task#4.

Related but NOT covering this: open issue 20261226T233030Z-connect-stopcontactmediaprocessing-404-names-the-wrong-resource-type.md describes the mirror-image wording defect on StopContactMediaProcessing (expected 'InstanceId', got 'CONTACT') and owns that operation's replay key; it does not carry this operation, these fixtures or this direction of the mislabelling.

## Evidence
Replay of trace set simparity-wire-aws-v1, service=connect, operation StartContactMediaProcessing - verdict mismatch, expected status 404, actual status 404, divergence key service=connect|StartContactMediaProcessing|status=404->404|keys=$.Message:

  $.Message: value_mismatch
    expected 'Resource not found of Type: CONTACT'
    got      'Resource not found of Type: InstanceId'

Representative step: fixture connect-contact-media-processing-start-refusals, step task#4.
Cluster members (7 steps, 4 fixtures): connect-contact-media-processing-start-refusals#task#4, connect-start-contact-media-processing-failure-mode-first#task#3, connect-start-contact-media-processing-unresolved-type-by-identifier-form#task#1, #task#2, #task#3, #task#6, start-contact-media-processing-request-refusals#task#4.

Message anatomy: fixed text 'Resource not found of Type: '; variable part is the token naming the resource that failed to resolve, derived from the request and the emulator's state - 'CONTACT' when the instance resolves and the contact does not, 'InstanceId' when the instance itself is unresolvable. HTTP status (404) and error type (ResourceNotFoundException) match; only that token diverges.

## Steps to Reproduce
1. Boot the emulator and bring up the connect service.
2. Create/seed a Connect instance so its InstanceId resolves.
3. Call StartContactMediaProcessing against that existing instance with a ContactId that names no contact in it: POST /contact/start-contact-media-processing with body {"InstanceId": "<existing instance id>", "ContactId": "<1..256 char id of no existing contact>", "ProcessorArn": "<arn>", "FailureMode": "<enum value>"}.
4. Expect HTTP 404 ResourceNotFoundException with Message 'Resource not found of Type: CONTACT'.
5. Observe HTTP 404 with Message 'Resource not found of Type: InstanceId' - the outer identifier, although the instance resolved and the contact is what could not be found.
