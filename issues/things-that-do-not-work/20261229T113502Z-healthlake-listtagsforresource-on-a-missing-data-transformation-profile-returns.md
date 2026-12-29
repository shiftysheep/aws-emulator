Issue-Source: trace-sweep-divergence
Issue-Trace: healthlake-profile-tag-key-bounds-and-case
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: healthlake-profile-tag-key-bounds-and-case
Issue-Shape-Id: com.amazonaws.healthlake#HealthLake
Issue-Key: healthlake|ListTagsForResource|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.healthlake#HealthLake
Issue-Trace-Services: com.amazonaws.healthlake#HealthLake
Issue-Commit: 1153b5df512c3c95c5b10cc883246fcd85e2148a

# ListTagsForResource on a missing data transformation profile returns the wrong not-found message text

> _Note: this issue was identified against the code base at commit `1153b5df512c3c95c5b10cc883246fcd85e2148a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Cause 1 of 1: ListTagsForResource answers a tag report for a data-transformation-profile ARN that resolves to no profile with the wrong error MESSAGE.

AWS: ListTagsForResource takes a required ResourceARN whose modelled AmazonResourceName pattern admits BOTH resource forms of this service (Smithy: ListTagsForResource.ResourceARN @length 1..1011, @pattern ^arn:aws(...)?:healthlake:[a-z0-9-]+:\d{12}:(datastore\/fhir\/.{32}|dataTransformationProfile\/[a-f0-9]{32})$; modelled errors ResourceNotFoundException (HTTP 404, doc "The requested data store was not found.") and ValidationException (HTTP 400, doc "The user input parameter was invalid.")). The model does not state the wording of the refusal, so for the message this is recorded behavior only: the recording shows the service refusing a dataTransformationProfile ARN that names no existing profile with HTTP 400 and the fixed sentence "The specified profile does not exist." Every part of that sentence is FIXED text — it contains no variable part at all: no profile id, no ARN and no account/region is quoted back from the request or from service state.

Emulator: for the same step the emulator answers HTTP 400 (status matches) and the same error code (the replay reports no divergence on the error-code key), but with the message "Profile '<profileId>' not found" — i.e. the crate's profile_not_found_message template, whose one variable part is the 32-character ProfileId taken from the request's ARN. Replay detail: "$.Message: value_mismatch (expected 'The specified profile does not exist.', got \"Profile '<32-hex profile id>' not found\")".

Why: a client that branches on, logs, or surfaces the service's error text sees a sentence AWS never emits. Anything matching the documented/recorded sentence (support tooling, retry classification keyed on message text, golden-output and snapshot tests, user-facing error surfacing) misfires against the emulator, and the emulator additionally LEAKS the requested profile id into a message AWS deliberately keeps identifier-free, so a test asserting the AWS wording can never pass.

Fix: belongs in the healthlake tag-report not-found path — the message the profile branch of the shared ARN resolver hands back, which ListTagsForResource lifts into its error. It is the message constant/template that is wrong, not the status or the error selection: the profile not-found text for the TAG REPORT surface must be the fixed sentence "The specified profile does not exist." with no interpolated identifier. Note the other profile-addressed surfaces have their own recorded wording, so the change must not be made by rewriting the shared profile template blindly.

Traces: healthlake-profile-tag-key-bounds-and-case#task#10 (ListTagsForResource, expected 400 / actual 400, $.Message value_mismatch). No open issue covers this; the only open healthlake issue is 20261024T000307Z-healthlake-transformdata-missing.md (TransformData has no handler), which is a different operation.

## Evidence
Replay cluster (verdict=mismatch, service=healthlake, operation=ListTagsForResource, divergence_key=service=healthlake|ListTagsForResource|status=400->400|keys=$.Message):
  expected_status: 400, actual_status: 400
  detail: $.Message: value_mismatch (expected 'The specified profile does not exist.', got "Profile '17cdcc08a569f86e06dbe39970b20b77' not found")
  affected: healthlake-profile-tag-key-bounds-and-case#task#10 (affected_count 1)

Expected (AWS, recorded): HTTP 400, Message = "The specified profile does not exist." — entirely fixed text, no request- or state-derived values.
Actual (emulator): HTTP 400, Message = "Profile '<profileId>' not found" — fixed text "Profile '" / "' not found" with the request ARN's 32-hex ProfileId interpolated (the recording's 17cdcc08a569f86e06dbe39970b20b77 is that run's value, not part of the requirement).

Source of the emulator wording:
  services/service-com-amazonaws-healthlake-healthlake/src/state.rs:322-324 — pub fn profile_not_found_message(profile_id) -> format!("Profile '{profile_id}' not found")
  services/service-com-amazonaws-healthlake-healthlake/src/state.rs:2416-2430 — tags_for_report(arn), the Profile branch that returns that sentence
  services/service-com-amazonaws-healthlake-healthlake/src/ops/list_tags_for_resource.rs:168-176 — handler lifting that string into the operation's error
Smithy model consulted: services/service-com-amazonaws-healthlake-healthlake/smithy-model/com-amazonaws-healthlake-healthlake.json (ListTagsForResource input/errors; ResourceNotFoundException httpError 404, ValidationException httpError 400).

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Replay fixture healthlake-profile-tag-key-bounds-and-case, step task#10: a healthlake ListTagsForResource whose ResourceARN is a well-formed arn:aws:healthlake:<region>:<account>:dataTransformationProfile/<32-hex-id> naming a profile the emulator holds no record of (the fixture reaches this after exercising profile tag-key bounds/case).
3. Observe the response: HTTP 400 with Message "Profile '<profileId>' not found".
4. Expected per the recording: HTTP 400 with Message exactly "The specified profile does not exist." (no identifier echoed).
