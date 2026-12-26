Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail.stop-logging-outside-home-region-rejected
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail.stop-logging-outside-home-region-rejected|run#22|AssertionError|assert refusal == expected, f"StopLogging from {away} answered {refusal!r}; expected {expected!r}"
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 42d6ff589f188c350fa279cff928f25c43e41ef9

# StopLogging on a single-Region trail addressed by ARN from another Region answers InvalidHomeRegionException/400 instead of TrailNotFoundException/404

> _Note: this issue was identified against the code base at commit `42d6ff589f188c350fa279cff928f25c43e41ef9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopLogging

## Description
Cause 1 of 1: the emulator resolves a trail ARN across Regions and then rejects the call with a home-Region error, where AWS cannot see the trail from the away Region at all and rejects it as unknown.

Failing check ids for this cause: cloudtrail.stop-logging-outside-home-region-rejected

AWS: A single-Region trail (IsMultiRegionTrail=false) exists only in its home Region; it has no shadow trail in any other Region. A StopLogging call sent to another Region's CloudTrail endpoint, even with the trail's full home-Region ARN as Name, therefore resolves nothing and is refused as an unknown trail. Smithy: StopLogging errors include both TrailNotFoundException (httpError 404, awsQueryError code TrailNotFound, doc "This exception is thrown when the trail with the given name is not found.") and InvalidHomeRegionException (httpError 400, code InvalidHomeRegion, doc "This exception is thrown when an operation is called on a trail from a Region other than the Region in which the trail was created."). InvalidHomeRegion is the answer for a trail that IS visible in the called Region but is not owned by it — the replicated (shadow) copy of a multi-Region trail; it is not the answer for a single-Region trail that the called Region does not host. The recorded AWS refusal is HTTP 404, Error.Code "TrailNotFoundException", Error.Message "Unknown trail: <trailArn> for the user: <accountId>". In that message the fixed text is "Unknown trail: " and " for the user: "; the variable parts are <trailArn>, the ARN exactly as the request supplied it in Name, and <accountId>, the calling account. The call must also be a no-op: the trail keeps logging (GetTrailStatus IsLogging stays true) and a later StopLogging in the home Region still stops it.

Emulator: StopLogging sent to the away Region with the home-Region ARN is refused with Error.Code "InvalidHomeRegionException" and Error.Message "This operation is not supported in <callingRegion>. Try the operation again in your home region, <homeRegion>." (recorded instance: "This operation is not supported in us-east-1. Try the operation again in your home region, us-west-2."), i.e. HTTP 400 / InvalidHomeRegion. The emulator is looking the trail up in a Region-agnostic store, finding the home-Region trail, comparing its home Region to the request Region and emitting the home-Region error — so a resource that should not be visible in the away Region is both found and reported on.

Why: a client that distinguishes "this trail does not exist here" from "this trail lives in another Region" is told the wrong thing, and with the wrong HTTP status. Code that treats TrailNotFoundException (404) as the signal to create or skip the trail in that Region, or that retries/branches on InvalidHomeRegionException (400) by re-targeting the home Region, takes the opposite branch against the emulator than against AWS. It also means the emulator leaks cross-Region trail existence: a single-Region trail is discoverable (and its home Region disclosed) through any Region's endpoint, which AWS does not do. Error-handling and multi-Region trail-management logic therefore cannot be exercised faithfully.

Fix: the StopLogging handler's trail resolution — resolve Name (bare name or ARN) only within the called Region's trail set, treating a single-Region trail whose home Region differs as not found, and reserve InvalidHomeRegionException for a trail that is present in the called Region as the replica of a multi-Region trail. The same Region-scoped resolution should be shared by the other by-name trail operations so the refusal is consistent, and the refusal must leave trail state untouched.

Traces: cloudtrail.stop-logging-outside-home-region-rejected (assertion: "StopLogging from us-east-1 answered ('InvalidHomeRegionException', 'This operation is not supported in us-east-1. Try the operation again in your home region, us-west-2.'); expected ('TrailNotFoundException', 'Unknown trail: arn:aws:cloudtrail:us-west-2:<account>:trail/<trail> for the user: <account>')").

## Evidence
Check cloudtrail.stop-logging-outside-home-region-rejected, check_cloudtrail_stop_logging_outside_home_region_rejected.py line 109.

Scenario: create a single-Region trail (IsMultiRegionTrail=false) in the home Region, StartLogging it, then call StopLogging(Name=<home-region trail ARN>) against a different Region's endpoint.

Expected (AWS, recorded): HTTP 404, Error.Code = "TrailNotFoundException", Error.Message = "Unknown trail: arn:<partition>:cloudtrail:<homeRegion>:<account>:trail/<trailName> for the user: <account>". Fixed text: "Unknown trail: " ... " for the user: ". Variable parts: the ARN as supplied in Name, and the caller's account id.

Actual (emulator): HTTP 400, Error.Code = "InvalidHomeRegionException", Error.Message = "This operation is not supported in <callingRegion>. Try the operation again in your home region, <homeRegion>." — recorded as "This operation is not supported in us-east-1. Try the operation again in your home region, us-west-2."

Smithy (com-amazonaws-cloudtrail-cloudtrail-20131101): StopLogging errors list TrailNotFoundException (httpError 404, awsQueryError TrailNotFound) and InvalidHomeRegionException (httpError 400, awsQueryError InvalidHomeRegion); the latter is documented for "an operation ... called on a trail from a Region other than the Region in which the trail was created", which applies to a trail visible in the called Region (a multi-Region shadow trail), not to a single-Region trail absent from it.

## Steps to Reproduce
1. In the home Region (e.g. us-west-2) create an S3 bucket with a CloudTrail write policy scoped to the trail ARN.
2. ct.create_trail(Name=<trail>, S3BucketName=<bucket>, IsMultiRegionTrail=False) and assert TrailARN == arn:<partition>:cloudtrail:<home>:<account>:trail/<trail>.
3. ct.start_logging(Name=<trailArn>); confirm GetTrailStatus IsLogging is true.
4. Using a CloudTrail client bound to a DIFFERENT Region (e.g. us-east-1), call stop_logging(Name=<home-region trailArn>).
5. Observe the emulator refuses with 400 InvalidHomeRegionException / "This operation is not supported in us-east-1. Try the operation again in your home region, us-west-2."; AWS refuses with 404 TrailNotFoundException / "Unknown trail: <trailArn> for the user: <account>".
6. Confirm the trail still reports IsLogging=true and that StopLogging from the home Region stops it.
