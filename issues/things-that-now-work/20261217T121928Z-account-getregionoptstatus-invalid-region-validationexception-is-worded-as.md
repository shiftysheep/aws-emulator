Issue-Source: trace-sweep-divergence
Issue-Trace: account-opt-in-region-listing-and-status-lookup
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: account-opt-in-region-listing-and-status-lookup
Issue-Shape-Id: com.amazonaws.account#Account
Issue-Key: account|GetRegionOptStatus|4xx->4xx|$.fieldList[*].message
Issue-Key: account|GetRegionOptStatus|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Trace-Services: com.amazonaws.account#Account
Issue-Commit: 00d86c379088350ba0d3298a92a681089a3b16d5

# account GetRegionOptStatus invalid-region ValidationException is worded as a region-code format refusal instead of the opt-in/opt-out sentence

> _Note: this issue was identified against the code base at commit `00d86c379088350ba0d3298a92a681089a3b16d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRegionOptStatus

## Description
Cause 1 of 1: the ValidationException the Account service raises for a RegionName that is not an opt-in/opt-out-eligible Region carries the wrong message, in both the top-level `message` and in `fieldList[0].message`.

AWS: GetRegionOptStatus takes RegionName (Smithy: GetRegionOptStatus.RegionName @required, target RegionName, @length min 1 max 50) and models ValidationException (Smithy: GetRegionOptStatus errors = AccessDeniedException 403, InternalServerException 500, TooManyRequestsException 429, ValidationException 400; ValidationException members: message @required @sensitive, reason -> ValidationExceptionReason with values [invalidRegionOptTarget, fieldValidationFailed], fieldList -> ValidationExceptionFieldList of ValidationExceptionField{name @required, message @required}). The model does not state the sentence, so this is recorded behavior: the recorded response is HTTP 400 ValidationException whose `message` is `<RegionName> is not a valid region for opt-in or opt-out.` and whose `fieldList[0].message` is the SAME sentence. The fixed text of that template is ` is not a valid region for opt-in or opt-out.` — including the terminal period — and the only variable part is the Region code, taken verbatim and UNQUOTED from the request's RegionName member. The status (400), the error code (ValidationException) and `reason` already agree; only the two message members diverge. (The concrete code `zz-nowhere-1` in the fixture is the request's value filling that template, not part of the requirement.)

Emulator: the same request is answered 400 ValidationException, but the top-level `message` reads `RegionName "<RegionName>" is not an Amazon Web Services Region code` and `fieldList[0].message` reads `"<RegionName>" is not an Amazon Web Services Region code`. Three things are wrong at once: the sentence is a generic "not a Region code" format complaint rather than AWS's opt-in/opt-out-eligibility sentence; the Region code is wrapped in double quotes where AWS leaves it bare; and the terminal period is dropped. The top-level form additionally prefixes the member name `RegionName `, which AWS's sentence does not carry, so the two message members are not even identical to each other the way the recording has them.

Why: a client that keys on this refusal cannot tell the two distinct Account-service conditions apart. AWS's sentence says the Region is not opt-in/opt-out-ELIGIBLE (a commercial always-on Region produces it too, not only a nonexistent code), whereas the emulator's says the value is not a Region CODE at all. Error-message matching in retry wrappers, opt-in onboarding tooling and test assertions that compare the sentence (or compare message to fieldList[0].message) break, and the quoting/period differences break any client doing exact-string comparison even when it reads the intent correctly.

Fix: the GetRegionOptStatus validation path in the account service crate — the region-eligibility check that builds the ValidationException. It must emit AWS's opt-in/opt-out sentence as both the top-level `message` and `fieldList[0].message` (identical strings), interpolating the request's RegionName bare, with the terminal period, and without the `RegionName ` member-name prefix. The sibling region-opt operations that share this validator (EnableRegion / DisableRegion / ListRegions) should be checked for the same wording.

Traces: account-opt-in-region-listing-and-status-lookup#task#4 (the only failing step of this fixture; the other 37 corpus steps passed). No open issue covers GetRegionOptStatus — the nearest account-service issues on file (20261214T184332Z-account-organizations-describeorganization..., 20261217T034112Z-account-organizations-reads-answer-200...) are about Organizations reads and do not carry this replay key.

## Evidence
Fixture account-opt-in-region-listing-and-status-lookup, step task#4, operation GetRegionOptStatus, verdict=mismatch.
Expected status 400, actual status 400 (status and error code agree).
$.message: expected 'zz-nowhere-1 is not a valid region for opt-in or opt-out.', got 'RegionName "zz-nowhere-1" is not an Amazon Web Services Region code'
$.fieldList[0].message: expected 'zz-nowhere-1 is not a valid region for opt-in or opt-out.', got '"zz-nowhere-1" is not an Amazon Web Services Region code'
Fixed text required: '<RegionName> is not a valid region for opt-in or opt-out.' — variable part is the request's RegionName, unquoted; 'zz-nowhere-1' is this run's value, not a requirement. Divergence key: service=account|GetRegionOptStatus|status=400->400|keys=$.fieldList[0].message,$.message

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), trace set simparity-wire-aws-v1.
2. Fixture account-opt-in-region-listing-and-status-lookup reaches step task#4: POST /getRegionOptStatus against the account service with a RegionName that is not eligible for opt-in/opt-out (the fixture uses zz-nowhere-1).
3. The response is HTTP 400 ValidationException as expected, but compare $.message and $.fieldList[0].message against the recorded response: the emulator serves the 'is not an Amazon Web Services Region code' wording (quoted region, no terminal period, member-name prefix on the top-level message) instead of '<RegionName> is not a valid region for opt-in or opt-out.' in both members.
