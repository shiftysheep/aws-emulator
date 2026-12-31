Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail.lookup-attribute-value-separators-count-twice-rejected cloudtrail.stop-logging-outside-home-region-rejected
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail.lookup-attribute-value-separators-count-twice-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected the lookup to be refused, but it succeeded: {result!r}")
Issue-Key: cloudtrail.stop-logging-outside-home-region-rejected|run#22|AssertionError|assert refusal == expected, f"StopLogging from {away} answered {refusal!r}; expected {expected!r}"
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 59dcbdce74ca3b862de9cba3d5b9c0fbc9b85f52

# cloudtrail: 2 causes — LookupEvents ignores the AttributeValue 2000-character ceiling and its two-character weighting, and StopLogging on a single-Region trail addressed from another Region answers InvalidHomeRegion instead of TrailNotFound

> _Note: this issue was identified against the code base at commit `59dcbdce74ca3b862de9cba3d5b9c0fbc9b85f52`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
Two net-new root causes in the CloudTrail emulator, both grounded in failing behavioral checks. Neither is covered by an open issue (the open CloudTrail issues concern audit-record attribution and CloudFormation trail stacks, e.g. 20261031T171713Z-cloudtrail-audit-records-are-attributed-to-the-ambient.md and 20261023T135552Z-cloudtrail-has-no-updatetrail-concurrency-control-cloudformation-never.md, not input validation or trail resolution).

Cause 1 of 2: LookupEvents does not enforce the LookupAttribute.AttributeValue length ceiling, nor the rule that separator characters weigh two against it.
Failing check: cloudtrail.lookup-attribute-value-separators-count-twice-rejected.
AWS: Smithy LookupAttribute.AttributeValue is @required with @length min 1, max 2000, and the member's own documentation states the rule: "The maximum length for the AttributeValue is 2000 characters. The following characters ('_', ' ', ',', '\n') count as two characters towards the 2000 character limit." A value whose weighted length exceeds the published maximum is refused with InvalidLookupAttributesException (HTTP 400, awsQueryError code InvalidLookupAttributes). The refusal message is the fixed sentence "The maximum attribute value length is <limit> characters." for a value that is over the limit in plain characters, and that sentence followed by the fixed clause " The following characters ('_', ' ', ',', '\n') count as two characters towards this limit." when the value is only over the limit once the separators are weighed twice. The only variable part of either message is <limit>, the published maximum (2000 in the current model); everything else is fixed text.
Emulator: no ceiling is applied at all. Any AttributeValue of any length — plain characters far past 2000, or a value built from '_', ' ', ',' or newline — is accepted and served HTTP 200 with an empty Events list. Only the floor (an empty value) is refused. The handler states this as a deliberate choice: services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/lookup_events.rs, the module doc and fn readable_attribute, which read only the floor and document "The CEILING is not read at all", with the member carrying skip_validation in crate::ops::types::lookup_events_types so the validating walk does not read it either.
Why: a client that builds a lookup filter from user input (an event name, a resource name, a user name) gets a 200 with zero events from the emulator where AWS refuses the request with InvalidLookupAttributesException. Boundary and negative tests pass against the emulator and fail against AWS, and a client that classifies an over-long filter by catching InvalidLookupAttributesException never sees that path, so the doubling rule for '_', ' ', ',' and newline is silently absent.
Fix: the LookupEvents handler's attribute validation (fn readable_attribute in src/ops/lookup_events.rs) — weigh each of '_', ' ', ',' and '\n' as two characters and the rest as one, refuse a value whose weighted length exceeds the member's published maximum with InvalidLookupAttributesException, and word the refusal with the plain sentence or the doubled sentence depending on whether the plain length alone already exceeds the limit. The member's skip_validation in src/ops/types needs to stay only insofar as the floor is answered in this class rather than as a ValidationException.

Cause 2 of 2: StopLogging addressed by a single-Region trail's own ARN from another Region is refused InvalidHomeRegionException instead of TrailNotFoundException.
Failing check: cloudtrail.stop-logging-outside-home-region-rejected.
AWS: Smithy StopLogging models both TrailNotFoundException (httpError 404, awsQueryError code TrailNotFound) and InvalidHomeRegionException (httpError 400, code InvalidHomeRegion); InvalidHomeRegionException is documented as "thrown when an operation is called on a trail from a Region other than the Region in which the trail was created". Recorded behavior: a SINGLE-Region trail has no shadow copy outside its home Region, so an endpoint in another Region does not resolve it at all and StopLogging naming its ARN is refused TrailNotFoundException with the message "Unknown trail: <trailArn> for the user: <accountId>" — fixed text "Unknown trail: " and " for the user: ", with <trailArn> taken from the request's Name and <accountId> from the caller's account. The trail keeps logging, and StopLogging from its home Region stops it. InvalidHomeRegionException is the answer for a trail the away Region DOES resolve but does not home (a multi-Region trail's shadow copy), not for a single-Region trail.
Emulator: the away-Region call is refused InvalidHomeRegionException with "This operation is not supported in <awayRegion>. Try the operation again in your home region, <homeRegion>." — a different error code, a different HTTP status (400 rather than CloudTrail's not-found status) and a different message. src/ops/stop_logging.rs:217-253 maps whatever crate::state::resolve_for_mutation classifies as TrailForMutation::HomedInAnotherRegion onto InvalidHomeRegionException; a single-Region trail pinned by its own ARN is being classified there instead of as TrailForMutation::Absent.
Why: a client that distinguishes "this trail does not exist here" from "wrong Region for this trail" — the usual cross-Region orchestration pattern — branches the wrong way, and a client catching TrailNotFoundException to treat a stale ARN as already gone sees an unhandled InvalidHomeRegionException instead.
Fix: the trail-resolution state that StopLogging (and the other mutating trail operations) call — crate::state::resolve_for_mutation / write_target in the CloudTrail crate's src/state.rs — must classify a single-Region trail named by an ARN homed in another Region as absent from the addressed Region, leaving HomedInAnotherRegion for a multi-Region trail's shadow copy, so StopLogging answers TrailNotFoundException with the "Unknown trail: <arn> for the user: <account>" message.

Traces: the two failing check ids listed in trace_ids; file and line citations above.

## Evidence
Replay of suite simparity-behavioral-aws-v1 (cloudtrail 152/158, 6 failed; the other four are OWNED by open issues).

Cause 1 — cloudtrail.lookup-attribute-value-separators-count-twice-rejected [mismatch]:
  AssertionError: expected the lookup to be refused, but it succeeded: {'Events': [], 'ResponseMetadata': {'RequestId': '...', 'HTTPStatusCode': 200, ...}}
The check first binary-searches for the accepted plain-character length and only then asserts the refusals; the search found no refusal anywhere up to 4096 plain characters, so the emulator enforces no ceiling at all.
  Expected (AWS): ('InvalidLookupAttributesException', 'The maximum attribute value length is 2000 characters.') for an over-long plain value, and ('InvalidLookupAttributesException', "The maximum attribute value length is 2000 characters. The following characters ('_', ' ', ',', '\\n') count as two characters towards this limit.") for a value that only exceeds it once '_', ' ', ',' or newline are weighed twice.
  Smithy: LookupAttribute.AttributeValue @required, @length 1..2000, member doc states the two-character rule verbatim. InvalidLookupAttributesException: httpError 400, awsQueryError InvalidLookupAttributes.
  Emulator source: services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/lookup_events.rs — module doc lines 14-18 and fn readable_attribute (around line 603) read only the floor; the doc comment above it says "The CEILING is not read at all".

Cause 2 — cloudtrail.stop-logging-outside-home-region-rejected [mismatch]:
  AssertionError: StopLogging from us-east-1 answered ('InvalidHomeRegionException', 'This operation is not supported in us-east-1. Try the operation again in your home region, us-west-2.'); expected ('TrailNotFoundException', 'Unknown trail: arn:aws:cloudtrail:us-west-2:<account>:trail/<trailName> for the user: <account>')
  (The ARN, trail name and account in the recorded message are per-run values filling the template; the requirement is the error code TrailNotFoundException, CloudTrail's not-found HTTP status, and the message template 'Unknown trail: <trailArn> for the user: <accountId>'.)
  Smithy: StopLogging errors include TrailNotFoundException (404/TrailNotFound) and InvalidHomeRegionException (400/InvalidHomeRegion, documented for a trail called from a Region other than the one it was created in).
  Emulator source: src/ops/stop_logging.rs:243-253 (HomedInAnotherRegion -> InvalidHomeRegionException) vs :254-271 (Absent -> TrailNotFoundException with crate::state::trail_not_found_arn_message); the classification comes from crate::state::resolve_for_mutation.

## Steps to Reproduce
Cause 1:
1. Against the emulator, call cloudtrail LookupEvents with LookupAttributes=[{AttributeKey: 'EventName', AttributeValue: 'q' * 2001}].
   Emulator: HTTP 200, {"Events": []}.
   AWS: HTTP 400 InvalidLookupAttributesException 'The maximum attribute value length is 2000 characters.'
2. Call it again with AttributeValue = '_' * 1001 (1001 raw characters, 2002 once weighed).
   Emulator: HTTP 200, {"Events": []}.
   AWS: HTTP 400 InvalidLookupAttributesException "The maximum attribute value length is 2000 characters. The following characters ('_', ' ', ',', '\n') count as two characters towards this limit."
   The same holds for ' ' * 1001, for 'q'*1999 + '\n', and for 'q'*1999 + ','.
3. Confirm the boundary still passes: AttributeValue = 'q' * 2000 and '_' * 1000 must be served HTTP 200.

Cause 2:
1. In region A (the trail's home), create an S3 bucket with the CloudTrail write policy and CreateTrail with IsMultiRegionTrail=false, then StartLogging; GetTrailStatus reports IsLogging true.
2. From any other region B, call StopLogging with Name = the trail's full home-Region ARN.
   Emulator: HTTP 400 InvalidHomeRegionException 'This operation is not supported in <B>. Try the operation again in your home region, <A>.'
   AWS: TrailNotFoundException 'Unknown trail: <trailArn> for the user: <accountId>'.
3. GetTrailStatus in region A must still report IsLogging true, and StopLogging from region A must then set it false (both already hold).
4. Re-replay cloudtrail.stop-logging-outside-home-region-rejected and cloudtrail.lookup-attribute-value-separators-count-twice-rejected to confirm.
