Issue-Source: trace-sweep-divergence
Issue-Trace: appconfig-create-extension-action-uri-length-bounds
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appconfig-create-extension-action-uri-length-bounds
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
Issue-Key: appconfig|CreateExtension|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig
Issue-Commit: 2419f098cfd0f0180a312fd8e0163d7f390d080e

# appconfig CreateExtension serves the generic constraint sentence for an over-bound action Uri instead of AppConfig's 'Extension URI <uri> ...' refusal

> _Note: this issue was identified against the code base at commit `2419f098cfd0f0180a312fd8e0163d7f390d080e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExtension

## Description
One cause (Cause 1 of 1): CreateExtension refuses an action Uri that is past its modelled length bound with the shared input validator's generic constraint sentence, not with the AppConfig-specific 'Extension URI <uri> ...' sentence AWS answers for an action URI it will not accept. Status (400) and error class (BadRequestException) agree; the Message does not.

AWS: Smithy (services/service-com-amazonaws-appconfig-amazonappconfig/smithy-model/com-amazonaws-appconfig-amazonappconfig.json) — Action$Uri targets appconfig#Uri, @length 1..2048; CreateExtension (POST /extensions, success 201) models BadRequestException httpError 400 with a free-form Message member. For an action URI AppConfig will not take, the recorded refusal is 400 BadRequestException whose Message is the AppConfig sentence that OPENS with the fixed lead-in 'Extension URI ' followed verbatim by the URI the request supplied — the replay's expected value for $.Message is 'Extension URI arn:aws:sqs:::uuuu…' with the whole supplied URI echoed. The fixed text of that sentence is the lead-in 'Extension URI ' plus the refusal clause that follows the echoed URI; the only variable part is the URI itself, taken from the request (the recording's 'arn:aws:sqs:::uuu…' value is one fill of that template, never part of it). The replay detail truncates the expected value at that ~2049-character URI, so the clause following the URI is not re-quotable from the replay output; Hypothesis: it is the same clause this emulator's own handler already serves for a URI that addresses nothing — 'Extension URI <uri> is not a valid ARN.' (services/service-com-amazonaws-appconfig-amazonappconfig/src/state/extension_bounds.rs:117), which the fixture's other steps pass on. What is grounded in the recording regardless of that clause is the FORM: the Message is an 'Extension URI <uri> …' sentence, and not a '1 validation error detected: Value … at … failed to satisfy constraint: …' sentence.

Emulator: answers 400 but with a different $.Message (replay verdict 'mismatch', divergence_key 'service=appconfig|CreateExtension|status=400->400|keys=$.Message', expected_status 400, actual_status 400, detail '$.Message: value_mismatch'). The handler never words this refusal: src/ops/create_extension.rs:223-232 states that "The URI's own `length 1..2048` is a modelled constraint the walk ahead of this handler already refuses", and src/state/extension_bounds.rs:20-28 likewise declines to restate it, so an over-bound Uri is refused by the shared schema walk and carries that walk's generic constraint sentence ('1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must have length less than or equal to 2048', the same formatter whose rendering is reported in the open/fixed issue 20261217T004948Z-appconfig-constraint-messages-substitute-a-count-for-the) rather than AppConfig's 'Extension URI <uri> …' sentence. Only the at-or-under-bound URIs in this fixture reach the handler sentence and pass.

Why: a client that reads AppConfig's refusals — matching the 'Extension URI ' lead-in to pull the offending URI back out of the Message, or pinning the refusal text — gets a sentence of a different shape for the one case where the URI is over-bound, so the same fault is reported two different ways depending on the URI's length and the client's extraction or assertion fails on the over-bound case.

Fix: CreateExtension's validation for Action$Uri — the length bound must be refused in the same voice as the rest of this member's refusals (the AppConfig 'Extension URI <uri> …' sentence produced alongside state::first_action_uri_rejection / state::extension_bounds::action_uri_addresses_nothing) instead of being delegated to the shared modelled-constraint walk's generic sentence.

Traces: appconfig-create-extension-action-uri-length-bounds#task#1.

## Evidence
Replay cluster (trace_set simparity-wire-aws-v1, 1221 steps, 1 mismatched): fixture_id 'appconfig-create-extension-action-uri-length-bounds', step_key 'task#1', service 'appconfig', operation 'CreateExtension', verdict 'mismatch', expected_status 400, actual_status 400, affected_count 1, stub_path '' and owned_by [] (nothing already covers it).
detail: "$.Message: value_mismatch (expected 'Extension URI arn:aws:sqs:::uuuu…')" — the expected string is the AppConfig sentence opening with the fixed lead-in 'Extension URI ' followed by the request's own action URI (an 'arn:aws:sqs:::' + filler value one character past appconfig#Uri's @length max of 2048); the emulator's actual $.Message is a different string (the shared walk's '1 validation error detected: Value '…' at '…' failed to satisfy constraint: Member must have length less than or equal to 2048' form). No other key in the response diverges — status 400 and x-amzn-errortype BadRequestException both match.
Smithy: Action$Uri -> appconfig#Uri @length min 1 max 2048; CreateExtension errors BadRequestException(400)/ConflictException(409)/InternalServerException(500)/ServiceQuotaExceededException(402); BadRequestException members {Message, Reason, Details}.
Emulator code: services/service-com-amazonaws-appconfig-amazonappconfig/src/ops/create_extension.rs:223-232 (the handler explicitly leaves the Uri length bound to the pre-handler walk) and services/service-com-amazonaws-appconfig-amazonappconfig/src/state/extension_bounds.rs:20-28,100-118 (the AppConfig-voiced 'Extension URI <uri> …' sentence, applied only to the addressability rule).
Related: the status-class half of this same fixture step was Cause 1 of the resolved issue 20261217T004948Z-appconfig-admits-requests-aws-refuses-across-extension-and (the request used to be accepted 201); the refusal is now raised, but its Message still diverges, and no open issue carries a replay key for this step.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or issue the call directly.
2. CreateExtension (POST /extensions) with a valid Name and an Actions map binding one modelled action point to an Action whose Uri is one character past appconfig#Uri's @length max of 2048 (the fixture uses an 'arn:aws:sqs:::' + filler value of 2049 characters).
3. Observe 400 BadRequestException — matching AWS — but read $.Message: the emulator serves the shared validator's '1 validation error detected: Value '…' at '…uri' failed to satisfy constraint: Member must have length less than or equal to 2048' sentence, while the recording's Message is AppConfig's 'Extension URI <the supplied URI> …' sentence.
4. Replay fixture appconfig-create-extension-action-uri-length-bounds, step task#1, and confirm $.Message no longer diverges while the other steps of that fixture (the at-bound and addressable URIs) keep passing.
