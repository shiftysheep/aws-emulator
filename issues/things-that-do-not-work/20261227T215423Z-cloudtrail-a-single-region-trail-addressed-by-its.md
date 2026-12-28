Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail.put-event-configuration-outside-home-region-rejected cloudtrail.put-event-selectors-outside-home-region-rejected
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail.put-event-configuration-outside-home-region-rejected|run#19|AssertionError|assert got == want, f"PutEventConfiguration from {away} answered {got!r}, expected {want!r}"
Issue-Key: cloudtrail.put-event-selectors-outside-home-region-rejected|run#24|AssertionError|assert (code, template) == ("InvalidHomeRegionException", _HOME_REFUSAL), (
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 62c4063caa877b2436b9bbc48a3f257736c3d9bc

# cloudtrail: a single-Region trail addressed by its home-Region ARN from another Region is refused TrailNotFoundException instead of InvalidHomeRegionException (PutEventSelectors, PutEventConfiguration)

> _Note: this issue was identified against the code base at commit `62c4063caa877b2436b9bbc48a3f257736c3d9bc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEventSelectors

## Description
Cause 1 of 1: the trail-write home-Region rule is applied only to the shadow copy of a MULTI-Region trail, so a SINGLE-Region trail addressed by its own (home-Region) trail ARN from a different Region is classified as not existing at all and refused with the wrong error class.

AWS: both operations are documented as home-Region-only. Smithy (services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/smithy-model/com-amazonaws-cloudtrail-cloudtrail-20131101.json): PutEventSelectors and PutEventConfiguration both declare InvalidHomeRegionException (HTTP 400, awsQueryError code InvalidHomeRegion), documented as "This exception is thrown when an operation is called on a trail from a Region other than the Region in which the trail was created"; the PutEventSelectors doc states "The PutEventSelectors operation must be called from the Region in which the trail was created; otherwise, an InvalidHomeRegionException exception is thrown." The recorded refusal is HTTP 400, Error.Code `InvalidHomeRegionException`, Error.Message "This operation is not supported in <called-region>. Try the operation again in your home region, <home-region>." — the two sentences are FIXED text; the only variable parts are the Region the call was made in and the Region the trail was created in, both taken from the request's endpoint Region and the stored trail. The emulator already words this message correctly in state.rs `invalid_home_region_message`; it just never reaches it for this trail class. A refused cross-Region call must also leave the trail's stored configuration unchanged.

Emulator: for a trail created with IsMultiRegionTrail=false and then addressed from another Region by the full home-Region ARN, both operations answer HTTP 400 with Error.Code `TrailNotFoundException`:
- PutEventConfiguration: `Unknown trail: <trail-name> for the user: <account-id>`
- PutEventSelectors: `Unknown trail: <trail-arn> for the user: <account-id>`
so the caller is told the trail does not exist rather than that it must be driven from its home Region (and the two operations do not even agree on how they name the subject).

Why: a client that handles InvalidHomeRegionException by retrying against the trail's home Region (the only recovery AWS offers, and the recovery the message dictates) never sees that code; it sees a not-found code and concludes the trail was deleted or was never created, aborting or re-creating a trail that exists. Cross-Region tooling and any code that distinguishes "wrong endpoint" from "no such resource" diverges.

Fix: the shared trail-write resolution in the service state — `write_target` / `resolve_for_mutation` and the `TrailWriteTarget`/`TrailForMutation` classification — must return the home-in-another-Region outcome whenever the identifier resolves to a trail the account homes in a different Region, including a single-Region trail named by a trail ARN that pins its home Region, instead of falling through to the Absent/not-found outcome. Both handlers already map that outcome onto InvalidHomeRegionException with the correct message, so no handler change is needed beyond keeping the two refusals' subjects consistent.

Traces: the two failing checks below; both address the trail by `arn:aws:cloudtrail:<home>:<account>:trail/<name>` from an away Region after creating it single-Region in the home Region.

## Evidence
check cloudtrail.put-event-configuration-outside-home-region-rejected:
  AssertionError: PutEventConfiguration from us-east-1 answered (400, 'TrailNotFoundException', 'Unknown trail: sim2real-behav-ct-home-c40b62fc4418 for the user: 000000000000'), expected (400, 'InvalidHomeRegionException', 'This operation is not supported in us-east-1. Try the operation again in your home region, us-west-2.')

check cloudtrail.put-event-selectors-outside-home-region-rejected:
  AssertionError: PutEventSelectors sent to us-east-1 for a trail homed in us-west-2 answered ('TrailNotFoundException', 'Unknown trail: arn:aws:cloudtrail:us-west-2:000000000000:trail/sim2real-behav-ct-home-8b584c74081e for the user: 000000000000')
  (expected Error.Code 'InvalidHomeRegionException' with message template 'This operation is not supported in <region>. Try the operation again in your home region, <region>.' naming both the called Region and the home Region)

Code path: services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/state.rs `write_target` (around lines 2846-2875) returns TrailWriteTarget::Absent when the ARN pinned a Region other than the request Region, and only yields HomedInAnotherRegion for a record that is `addressable_from` the calling Region (i.e. a multi-Region trail's shadow copy). resolve_for_mutation (around lines 2879-2910) forwards that to TrailForMutation::Absent, which ops/put_event_selectors.rs (around lines 313-333) and ops/put_event_configuration.rs (lines 508-520) render as TrailNotFoundException. The correct message helper already exists at state.rs `invalid_home_region_message` (around line 695).

## Steps to Reproduce
1. In region us-west-2 create an S3 bucket with a CloudTrail-writable policy, then CreateTrail(Name=<name>, S3BucketName=<bucket>, IsMultiRegionTrail=false). Note TrailARN = arn:aws:cloudtrail:us-west-2:<account>:trail/<name>.
2. Using a cloudtrail client pointed at a DIFFERENT Region (e.g. us-east-1), call PutEventSelectors(TrailName=<that ARN>, EventSelectors=[{ReadWriteType: ReadOnly, IncludeManagementEvents: true}]).
   Observed: 400 TrailNotFoundException 'Unknown trail: <arn> for the user: <account>'. Expected: 400 InvalidHomeRegionException 'This operation is not supported in us-east-1. Try the operation again in your home region, us-west-2.'
3. Likewise call PutEventConfiguration(TrailName=<that ARN>, AggregationConfigurations=[{EventCategory: Data, Templates: [API_ACTIVITY]}]) against us-east-1.
   Observed: 400 TrailNotFoundException 'Unknown trail: <name> for the user: <account>'. Expected the same InvalidHomeRegionException refusal.
4. Verify the refused calls changed nothing, and that the identical calls sent to us-west-2 succeed.
