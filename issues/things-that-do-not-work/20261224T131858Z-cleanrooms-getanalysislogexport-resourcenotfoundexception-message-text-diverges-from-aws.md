Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-analysis-log-export-membership-reads
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-analysis-log-export-membership-reads cleanrooms-collaboration-lookup-not-found-surface
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|GetAnalysisLogExport|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: 2fce38ae545abf3658baff0ac51a9c238e83898b

# cleanrooms GetAnalysisLogExport ResourceNotFoundException message text diverges from AWS wording

> _Note: this issue was identified against the code base at commit `2fce38ae545abf3658baff0ac51a9c238e83898b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAnalysisLogExport

## Description
Cause 1 of 1: cleanrooms GetAnalysisLogExport returns the correct 404 / ResourceNotFoundException for an analysis log export that does not exist under the named membership, but the exception's `message` member carries the emulator's own home-grown phrasing instead of the message AWS words for this error class. The status, the error shape and the sibling `resourceId`/`resourceType` members all match; only `$.message` diverges.

AWS: Smithy (services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda) - GetAnalysisLogExport, GET /memberships/{membershipIdentifier}/analysislogexports/{analysisLogExportIdentifier}, errors include ResourceNotFoundException (errorKind client, httpError 404) whose members are the required `message`, `resourceId` and `resourceType`. The model constrains the message's existence but not its text, so the required wording is recorded behavior only: AWS answers 404 ResourceNotFoundException with a message of the fixed form "Query analysis log export '<analysisLogExportIdentifier>' not found for membership '<membershipIdentifier>'. Verify that the export ID is correct and try again." In that template the fixed text is "Query analysis log export '", "' not found for membership '", and "'. Verify that the export ID is correct and try again."; the two quoted values are variables taken straight from the request path labels (the analysis-log-export identifier and the membership identifier respectively). The recorded id values in the fixture (export 5e5e5e5e-7c7c-4d4d-9a9a-fcbead594a3b, membership cbea1e73-8317-41ff-a0e0-18036a631c6a) only fill that template for one run and are not themselves part of the requirement.

Emulator: for the same request the emulator answers 404 but with `$.message` = 'membership <membershipIdentifier> holds no analysis log export <analysisLogExportIdentifier>' - a different sentence entirely: the two identifiers are in the opposite order, they are unquoted, the resource noun phrase "Query analysis log export" is gone, and the remediation sentence "Verify that the export ID is correct and try again." is absent.

Why: an error message is part of the contract clients consume. Callers that surface the service message to operators (CLI output, CloudTrail/incident triage, log scraping) see text that no AWS runbook or support article matches, and the remediation hint AWS supplies is missing, so a developer debugging a bad export ID gets no guidance. Tests and tooling that assert on the AWS message - including fixtures that pin the resource noun or the trailing remediation clause - fail against the emulator even though the status code and error shape are right, and the reversed subject/object ordering makes naive parsers attribute the missing id to the wrong field.

Fix: the GetAnalysisLogExport handler's not-found path in the cleanrooms crate - specifically wherever the ResourceNotFoundException for a missing analysis log export is constructed. It must build `message` from the AWS template above, interpolating the export identifier and membership identifier from the request path labels in AWS's order, rather than emitting the emulator's own phrasing. The same not-found message builder should be reused for every analysis-log-export lookup so the collaboration-lookup path agrees.

Traces: cleanrooms-analysis-log-export-membership-reads#task#6 (representative) and cleanrooms-collaboration-lookup-not-found-surface#task#5, both clustered on service=cleanrooms|GetAnalysisLogExport|status=404->404|keys=$.message. Note: this is distinct from the already-open issue 20261224T034804Z-cleanrooms-refusal-fidelity-deleteintermediatetable-succeeds-on-an-already..., which covers StartAnalysisLogExport/DeleteIntermediateTable refusal fidelity and does not carry this replay key.

## Evidence
Replay step cleanrooms-analysis-log-export-membership-reads#task#6 (GET /memberships/cbea1e73-8317-41ff-a0e0-18036a631c6a/analysislogexports/5e5e5e5e-7c7c-4d4d-9a9a-fcbead594a3b):
  expected status 404, actual status 404 (status and error shape agree)
  $.message: value_mismatch
    expected: "Query analysis log export '5e5e5e5e-7c7c-4d4d-9a9a-fcbead594a3b' not found for membership 'cbea1e73-8317-41ff-a0e0-18036a631c6a'. Verify that the export ID is correct and try again."
    actual:   'membership cbea1e73-8317-41ff-a0e0-18036a631c6a holds no analysis log export 5e5e5e5e-7c7c-4d4d-9a9a-fcbead594a3b'
Fixed text required by AWS: "Query analysis log export '" ... "' not found for membership '" ... "'. Verify that the export ID is correct and try again." Variable parts: the analysis-log-export identifier and the membership identifier, both taken from the request's httpLabel path members.
Affected cluster members (2): cleanrooms-analysis-log-export-membership-reads#task#6, cleanrooms-collaboration-lookup-not-found-surface#task#5.
Model reference: GetAnalysisLogExport errors -> ResourceNotFoundException {message (required), resourceId (required), resourceType (required)}, httpError 404.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from the checkout.
2. Create (or reference) a cleanrooms membership and then issue GET /memberships/{membershipIdentifier}/analysislogexports/{analysisLogExportIdentifier} for an analysis-log-export identifier that does not exist under that membership (a well-formed 36-char UUID satisfying the @pattern, so validation passes and the lookup reaches the not-found path).
3. Observe the response: HTTP 404 with a ResourceNotFoundException body.
4. Inspect $.message. The emulator returns 'membership <membershipId> holds no analysis log export <exportId>' instead of AWS's "Query analysis log export '<exportId>' not found for membership '<membershipId>'. Verify that the export ID is correct and try again."
5. Equivalently, replay the wire corpus and observe steps cleanrooms-analysis-log-export-membership-reads#task#6 and cleanrooms-collaboration-lookup-not-found-surface#task#5 reporting a $.message value_mismatch.
