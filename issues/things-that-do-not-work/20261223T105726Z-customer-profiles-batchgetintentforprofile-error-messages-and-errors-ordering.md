Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-batch-get-intent-for-profile-partial-success
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-batch-get-intent-for-profile-partial-success
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|BatchGetIntentForProfile|2xx->2xx|$.Errors[*]
Issue-Key: customer-profiles|BatchGetIntentForProfile|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 1a6290f839086cfb967d6d177c8e68df35c0b295

# customer-profiles BatchGetIntentForProfile error messages and Errors ordering diverge from AWS

> _Note: this issue was identified against the code base at commit `1a6290f839086cfb967d6d177c8e68df35c0b295`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetIntentForProfile

## Description
BatchGetIntentForProfile diverges from AWS in three independent places: the per-intent IntentError entries it returns on a partial success (both their order and their message text), the ResourceNotFoundException message when the request key resolves to no profile, and the BadRequestException message when the request key resolves to more than one profile. THREE causes are bundled here; all three must be closed.

Cause 1 of 3: Errors list order and IntentError.Message wording on partial success (fixture customer-profiles-batch-get-intent-for-profile-partial-success, step task#5).
AWS: Smithy: BatchGetIntentForProfile output members Intents:IntentResultList and Errors:IntentErrorList are both @required, length 0..10; IntentError = {IntentType (@required enum), Code (@required IntentErrorCode enum: INSUFFICIENT_DATA|INTENT_NOT_ENABLED|INTERNAL_SERVER_ERROR), Message (length 0..1024, doc "A message that describes the error.")}. The model does not fix the message text or the list order, so recorded behavior only: AWS emits one Errors entry per intent that could not be generated, in the SAME order as the request's Intents list, and each entry's Message is a fixed sentence selected by Code, with no variable parts:
  - Code INTENT_NOT_ENABLED -> "This intent is not enabled for the domain. Enable the intent, and try again." (entirely fixed text)
  - Code INSUFFICIENT_DATA -> "There is not enough profile data to resolve this intent. Try again after more activity is recorded for the profile." (entirely fixed text)
Emulator: status 200 matches, but the Errors list is emitted in the reverse of the request's intent order (recorded step: Errors[0] carries IntentType UPGRADE_UPSELL_PROPENSITY / Code INTENT_NOT_ENABLED in AWS, while the emulator puts PRICE_SENSITIVITY / INSUFFICIENT_DATA at index 0 and UPGRADE_UPSELL_PROPENSITY / INTENT_NOT_ENABLED at index 1), and both messages use emulator-invented wording: "The profile doesn't have enough recent activity to generate this intent." instead of the INSUFFICIENT_DATA sentence above, and "The intent type isn't enabled in the intent definition." instead of the INTENT_NOT_ENABLED sentence above. The IntentType-to-Code pairing itself is correct; only the position in the list and the message text are wrong.
Why: a client that reads Errors positionally to line up failures with the intents it asked for attributes each failure to the wrong intent, and a client that surfaces or matches on the message string (operator UI, log assertion, runbook) shows text that never appears in AWS, so the "enable the intent" remediation AWS spells out is lost.
Fix: the BatchGetIntentForProfile handler's response assembly in the customer-profiles service crate - build Errors by walking the request's Intents list in order, and move the per-Code message text into a single fixed table keyed by IntentErrorCode.
Traces: customer-profiles-batch-get-intent-for-profile-partial-success#task#5 (cluster also covers #task#10).

Cause 2 of 3: ResourceNotFoundException message names the key NAME instead of the key VALUE (fixture customer-profiles-batch-get-intent-for-profile-partial-success, step task#6).
AWS: Smithy: ResourceNotFoundException, errorKind client, httpError 404, member Message; doc "The requested resource does not exist, or access was denied." The model does not fix the text, so recorded behavior only: when KeyName/KeyValues resolve to no profile AWS answers 404 ResourceNotFoundException with Message "Profile <keyValue> was not found." - fixed text "Profile " + " was not found." with the single variable part taken from the request's KeyValues entry (in the recording the profile id 0000804421ea2fb1af1ff9a4a3a8108b; that literal is the template's filler, not part of it).
Emulator: status 404 and the error shape match, but Message is "No profile matches the search key '_profileId'." - different fixed text, and it interpolates the request's KeyName rather than the KeyValue, so the identifier the caller searched for never appears in the response.
Why: a caller cannot tell WHICH of the up-to-10 KeyValues it submitted was not found, because the emulator echoes the key name (identical for every value in the batch) instead of the value; error-message assertions and user-facing "profile X not found" rendering both break.
Fix: the BatchGetIntentForProfile handler's profile-key resolution/error path in the customer-profiles service crate - format the not-found message from the unresolved KeyValues entry using AWS's fixed wording.
Traces: customer-profiles-batch-get-intent-for-profile-partial-success#task#6.

Cause 3 of 3: BadRequestException message for an ambiguous key uses non-AWS wording (fixture customer-profiles-batch-get-intent-for-profile-partial-success, step task#7).
AWS: Smithy: BadRequestException, errorKind client, httpError 400, member Message; doc "The input you provided is invalid." Input members KeyName (@required, length 1..64, pattern ^[a-zA-Z0-9_-]+$) and KeyValues (@required, length 1..10). The model does not fix the text, so recorded behavior only: when the supplied KeyName/KeyValues match more than one profile AWS answers 400 BadRequestException with Message "KeyName <keyName> with the given KeyValues matches more than one profile." - fixed text "KeyName " + " with the given KeyValues matches more than one profile." with the single variable part taken from the request's KeyName member (in the recording _account).
Emulator: status 400 and the error shape match, but Message is "The search key '_account' matches more than one profile." - it quotes the key name and drops both the "KeyName" prefix and the "with the given KeyValues" clause, so the sentence differs from AWS's for this error class.
Why: the client is told nothing about which part of the input is ambiguous in AWS's terms (KeyName plus the KeyValues supplied with it), and any assertion or message-matching on the documented sentence fails against the emulator.
Fix: the BatchGetIntentForProfile handler's validation in the customer-profiles service crate - emit AWS's fixed ambiguous-key sentence with the request's KeyName substituted.
Traces: customer-profiles-batch-get-intent-for-profile-partial-success#task#7.

Note: open issue 20261218T044927Z-customer-profiles-success-responses-serialize-members-aws-omits.md and 20261218T044927Z-customer-profiles-list-and-search-result-sets-diverge.md cover other customer-profiles response-shape/order gaps; neither names BatchGetIntentForProfile or any of the three steps above, so these causes are net-new.

## Evidence
Replay of trace set simparity-wire-aws-v1 (76 fixtures, 623 steps, 566 passed, score 90.9%):

Cause 1 - fixture customer-profiles-batch-get-intent-for-profile-partial-success step task#5 (cluster: also task#10), BatchGetIntentForProfile, verdict mismatch, expected status 200 / actual 200:
  $.Errors[0]: expected {'Code': 'INTENT_NOT_ENABLED', 'IntentType': 'UPGRADE_UPSELL_PROPENSITY', 'Message': 'This intent is not enabled for the domain. Enable the intent, and try again.'}, got {'IntentType': 'PRICE_SENSITIVITY', 'Code': 'INSUFFICIENT_DATA', 'Message': "The profile doesn't have enough recent activity to generate this intent."}
  $.Errors[1]: expected {'Code': 'INSUFFICIENT_DATA', 'IntentType': 'PRICE_SENSITIVITY', 'Message': 'There is not enough profile data to resolve this intent. Try again after more activity is recorded for the profile.'}, got {'IntentType': 'UPGRADE_UPSELL_PROPENSITY', 'Code': 'INTENT_NOT_ENABLED', 'Message': "The intent type isn't enabled in the intent definition."}

Cause 2 - same fixture, step task#6, verdict mismatch, expected status 404 / actual 404:
  $.Message: expected 'Profile 0000804421ea2fb1af1ff9a4a3a8108b was not found.', got "No profile matches the search key '_profileId'."

Cause 3 - same fixture, step task#7, verdict mismatch, expected status 400 / actual 400:
  $.Message: expected 'KeyName _account with the given KeyValues matches more than one profile.', got "The search key '_account' matches more than one profile."

Model evidence (services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json): BatchGetIntentForProfile POST /domains/{DomainName}/intents/{IntentDomain}/batch-get-for-profile, code 200, errors AccessDeniedException(403), BadRequestException(400), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429); output Intents/Errors both @required length 0..10; IntentError{IntentType,Code,Message(0..1024)}; IntentErrorCode values INSUFFICIENT_DATA|INTENT_NOT_ENABLED|INTERNAL_SERVER_ERROR.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus, trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture customer-profiles-batch-get-intent-for-profile-partial-success step task#5 - call BatchGetIntentForProfile on the fixture's domain with Intents containing one intent that is not enabled in the intent definition and one intent for which the profile has too little data, in that request order. Observe 200 with Errors in reverse request order and with the emulator's own message sentences instead of AWS's 'This intent is not enabled for the domain. Enable the intent, and try again.' / 'There is not enough profile data to resolve this intent. Try again after more activity is recorded for the profile.'
3. Cause 2: step task#6 - same operation with KeyName/KeyValues that resolve to no profile. Observe 404 ResourceNotFoundException whose Message quotes the KeyName ('_profileId') instead of AWS's 'Profile <keyValue> was not found.'
4. Cause 3: step task#7 - same operation with a KeyName/KeyValues pair that matches more than one profile. Observe 400 BadRequestException whose Message is "The search key '<keyName>' matches more than one profile." instead of AWS's 'KeyName <keyName> with the given KeyValues matches more than one profile.'
