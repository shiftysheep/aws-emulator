Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lightsail.bucket-unknown-versioning-and-bundle-rejected lightsail.cost-estimate-start-before-current-month-rejected
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail.bucket-unknown-versioning-and-bundle-rejected|run#7|AssertionError|assert got == ("InvalidInputException", "The versioning Paused you provided is not valid."), (
Issue-Key: lightsail.cost-estimate-start-before-current-month-rejected|run#7|AssertionError|assert code == "InvalidInputException", f"an early start time answered code {code!r}"
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: d187cd762d4e36d5493388cdb91e1009fda10cd0

# lightsail: UpdateBucket's unknown-versioning refusal carries emulator-authored text, and GetCostEstimate resolves the resource before validating the window (2 causes)

> _Note: this issue was identified against the code base at commit `d187cd762d4e36d5493388cdb91e1009fda10cd0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateBucket

## Description
Two net-new root causes in the lightsail emulator, both on refusal paths. This bundle has 2 causes and BOTH must be closed before submitting.

Cause 1 of 2: UpdateBucket refuses a versioning value outside the modelled set with emulator-authored message text.
  AWS: Smithy (com.amazonaws.lightsail#Lightsail_20161128) models UpdateBucketRequest.versioning -> NonEmptyString (pattern \S) and documents exactly two accepted options, "Enabled" and "Suspended"; UpdateBucket's modelled errors include InvalidInputException (httpError 400). A value outside that set is refused 400 InvalidInputException with the message template "The versioning <value> you provided is not valid." — the fixed text is "The versioning " ... " you provided is not valid." and the only variable part is <value>, echoed verbatim from the request's `versioning` member (the recorded refusal for versioning 'Paused' reads "The versioning Paused you provided is not valid."; 'Paused' is this request's value filling the template, not part of it).
  Emulator: refuses with the right code, InvalidInputException, but its own prose: "versioning 'Paused' is not a versioning state a bucket can be asked for; specify Enabled or Suspended" — different fixed text, the value single-quoted, and an appended remediation clause AWS does not serve.
  Why: a client (or a test, log scraper or support tool) that matches AWS's refusal text, or reconstructs the offending value by stripping AWS's fixed prefix/suffix, never matches and cannot recover the value; the message is a requirement of the error class, not an environment detail.
  Fix: the validation of the `versioning` member in UpdateBucket's handler in the lightsail service crate's ops module — the rejection must carry AWS's template with the request's value interpolated. Note the same check goes on to assert UpdateBucketBundle's unknown-bundle refusal reads "The bundle id <bundleId> you provided is not valid."; the check aborts at the versioning assertion, so once this is fixed re-replay it to confirm the bundle-id refusal too.
  Traces: lightsail.bucket-unknown-versioning-and-bundle-rejected.

Cause 2 of 2: GetCostEstimate looks the resource up before validating the time window, so a window that starts before the current month is answered as a missing resource.
  AWS: Smithy models GetCostEstimate with required resourceName, startTime and endTime (IsoDate), and errors InvalidInputException (400) and NotFoundException (404). AWS validates the request's window FIRST: a startTime earlier than the first second of the current UTC month is refused 400 InvalidInputException with the message template "Enter a StartTime that begins during the current month <YYYY-MM-DD HH:MM:SS> +0000 UTC." — fixed text around one variable, the first instant of the current UTC month (day 1, 00:00:00), derived from service state (the clock), not from the request. Only once the window passes does the name lookup run and refuse the absent resource with "The following resource was not found: <resourceName>." (fixed text, <resourceName> copied from the request).
  Emulator: for a request whose startTime is one second before the current month's start AND whose resourceName was never created, it answers code 'NotFoundException' — it resolved the name first and never ran the window check, so the window rule is unreachable for any name that does not exist.
  Why: the caller is told the wrong thing is wrong. It creates or renames the resource, retries with the same window, and is refused again on a rule it was never shown; code-based error handling branches to a resource-provisioning path instead of a parameter-correction path. The already-fixed issue 20261127T163509Z-lightsail-missing-resource-refusals-use-notfoundexception-and-precede.md established this validate-before-lookup ordering for the GUI-session and metric-data handlers; it did not cover GetCostEstimate, which still orders the two the other way.
  Fix: ordering in GetCostEstimate's handler in the lightsail service crate's ops module — the startTime/endTime window validation must run before the resourceName state lookup.
  Traces: lightsail.cost-estimate-start-before-current-month-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (72/91 passed; service lightsail 67/70).

Cause 1 — [mismatch] lightsail.bucket-unknown-versioning-and-bundle-rejected:
  check_lightsail_bucket_unknown_versioning_and_bundle_rejected.py line 90 asserts the refusal of UpdateBucket(bucketName=<new bucket>, versioning="Paused") equals ("InvalidInputException", "The versioning Paused you provided is not valid.").
  AssertionError: UpdateBucket with versioning 'Paused' was refused with ('InvalidInputException', "versioning 'Paused' is not a versioning state a bucket can be asked for; specify Enabled or Suspended").
  Expected message: The versioning Paused you provided is not valid.
  Actual message:   versioning 'Paused' is not a versioning state a bucket can be asked for; specify Enabled or Suspended
  Error code matches (InvalidInputException); only the message text diverges.

Cause 2 — [mismatch] lightsail.cost-estimate-start-before-current-month-rejected:
  check_lightsail_cost_estimate_start_before_current_month_rejected.py line 41 asserts the refusal code of GetCostEstimate(resourceName=<never created>, startTime=<current month start minus 1s>, endTime=<now>) is "InvalidInputException" with message "Enter a StartTime that begins during the current month <month start> +0000 UTC.".
  AssertionError: an early start time answered code 'NotFoundException'.
  The same check then asserts that with startTime exactly at the month start the refusal is InvalidInputException "The following resource was not found: <name>." — i.e. the lookup refusal is expected only after the window passes.

Model check (services/service-com-amazonaws-lightsail-lightsail-20161128/smithy-model/com-amazonaws-lightsail-lightsail-20161128.json): UpdateBucketRequest.versioning documents only Enabled and Suspended; both UpdateBucket and GetCostEstimate model InvalidInputException (httpError 400) and NotFoundException (httpError 404).

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: CreateBucket(bucketName=<fresh lowercase name>, bundleId="small_1_0"), then call UpdateBucket(bucketName=<that name>, versioning="Paused") and read Error.Code and Error.Message. Expected: InvalidInputException / "The versioning Paused you provided is not valid."; observed: InvalidInputException with the emulator's own "versioning 'Paused' is not a versioning state a bucket can be asked for; specify Enabled or Suspended". Then call UpdateBucketBundle(bucketName=<that name>, bundleId="sim2real_9_9") and check it reads "The bundle id sim2real_9_9 you provided is not valid.".
3. Cause 2: call GetCostEstimate(resourceName=<a name never created>, startTime=<first second of the current UTC month minus one second>, endTime=<now>). Expected: InvalidInputException "Enter a StartTime that begins during the current month <YYYY-MM-DD HH:MM:SS> +0000 UTC."; observed: code NotFoundException. Then repeat with startTime=<first second of the current UTC month>: expected InvalidInputException "The following resource was not found: <name>.".
4. Or replay the two behavioral checks directly: lightsail.bucket-unknown-versioning-and-bundle-rejected and lightsail.cost-estimate-start-before-current-month-rejected.
