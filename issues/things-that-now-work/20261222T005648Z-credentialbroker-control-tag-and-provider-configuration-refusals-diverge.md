Issue-Source: trace-sweep-divergence
Issue-Trace: credentialbroker-control-pool-tag-and-page-size-limits
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: credentialbroker-control-pool-tag-and-page-size-limits credentialbroker-control-provider-names-type-and-pool-updates
Issue-Shape-Id: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Key: credentialbroker-control|TagResource|4xx->2xx|$
Issue-Key: credentialbroker-control|TagResource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: credentialbroker-control|TagResource|4xx->2xx|status
Issue-Key: credentialbroker-control|UpdateCredentialProvider|4xx->4xx|$.message
Issue-Key: credentialbroker-control|UpdateCredentialProvider|4xx->4xx|$.reason
Issue-Finder-Service: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Trace-Services: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Commit: e84de4d0232870c597d209c754debe3a70cb9415

# credentialbroker-control: tag and provider-configuration refusals diverge (empty tags accepted, wrong ValidationException reason)

> _Note: this issue was identified against the code base at commit `e84de4d0232870c597d209c754debe3a70cb9415`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource, UpdateCredentialProvider

## Description
TWO net-new root causes in how the CredentialBroker Control emulator (AWSTesseraControlPlane, restJson1) refuses invalid requests: one request AWS rejects is accepted outright, and one rejection is classified and worded as a different validation failure. Both causes must be closed before this issue is submitted.

Related, and NOT covering these: 20261217T142433Z-credentialbroker-control-refusal-bodies-diverge-validation-messages-echo.md carries the CreateCredentialProvider / CreateCredentialProviderPool / UntagResource / GetCredentialProviderPool / ListCredentialProviderPools refusal keys, and 20261219T200531Z-credentialbroker-control-tag-writes-never-persist-so-listtagsforresource.md carries the tag-persistence keys. Neither carries the two replay keys below — the replay report attributes both clusters to no open issue.

=== Cause 1 of 2: TagResource accepts an empty tags map with 200 where AWS refuses it with 400 ValidationException ===
AWS: Smithy: TagResourceRequest.tags is @required and targets TagMap with a member-level @length min 1, max 50 (the TagMap shape itself is 0..50, so the minimum of one entry is the operation's own constraint); TagResource models ValidationException with httpError 400. The recorded refusal is HTTP 400 with an x-amzn-errortype header naming the error and a body whose message is "Tags are missing from request" — that message is entirely FIXED text for this error class, with no variable parts taken from the request or from state (it names no key, no value and no resource). ValidationException.reason is @required in the model, so the body also carries a reason member.
Emulator: the same request answers HTTP 200 with an empty body — the empty map is treated as a successful no-op tagging call (status: expected 400, got 200; $: empty_body (expected {'message': 'Tags are missing from request'}, got {}); $headers.x-amzn-errortype: missing).
Why: the request never applied any tag, so a client that calls TagResource with a map its own code built (a filtered or templated tag set that came out empty) is told the tagging succeeded and moves on; against AWS that call fails loudly and the client retries or reports it. A success for a request AWS refuses is the worst class of divergence: it silently changes control flow and hides a bug in the caller.
Fix: TagResource input validation in the operation's handler — enforce the tags member's minimum of one entry before any state mutation and raise ValidationException (400) with the service's fixed message, rather than falling through to the tagging path.
Traces: credentialbroker-control-pool-tag-and-page-size-limits#task#4.

=== Cause 2 of 2: an update whose configuration union does not match the provider's type is reported as IMMUTABLE_FIELD_CHANGE instead of UNSUPPORTED_CONFIGURATION ===
AWS: Smithy: UpdateCredentialProviderRequest.providerConfigurationInput targets the CredentialProviderConfigurationInput union {oauthConfiguration, apiKeyConfiguration} and is documented "Type-specific fields to update. Omit to change only the name; within that member, omit any field to leave it unchanged. The member must match the provider's existing type." ValidationException carries @required message and @required reason (ValidationExceptionReason). For this failure the recorded 400 reports reason = "UNSUPPORTED_CONFIGURATION" — modeled as "Every field is individually valid, but the service does not support this combination" — with message "configuration must specify apiKeyConfiguration for an API key credential provider." In that message the sentence frame is FIXED ("configuration must specify <member> for a<n> <type> credential provider."); the variable parts are the configuration member name the provider's existing type demands (apiKeyConfiguration / oauthConfiguration) and the provider-type wording, both derived from the stored provider, not from the request. The sibling reason IMMUTABLE_FIELD_CHANGE is modeled for "the update tried to change a field that is fixed once the resource is created, such as its vendor or its provider type" — the provider type itself is not an input member of UpdateCredentialProvider, so a mismatched configuration union is not a change to it.
Emulator: the refusal is HTTP 400 as expected but carries $.reason = "IMMUTABLE_FIELD_CHANGE" and the emulator-authored message "An update cannot change the provider type".
Why: reason is exactly the member AWS documents for branching in code ("Use reason to branch in code and message for the human-readable detail"). A client that retries or re-derives the configuration on UNSUPPORTED_CONFIGURATION, and that treats IMMUTABLE_FIELD_CHANGE as permanently fatal, takes the wrong branch; and the message does not tell the operator which configuration member the provider actually requires, which is the whole content of AWS's text.
Fix: the UpdateCredentialProvider handler's configuration validation — when the supplied union member does not match the stored provider's type, raise ValidationException with reason UNSUPPORTED_CONFIGURATION and the service's message naming the configuration member that type requires, instead of classifying it as an immutable-field change.
Traces: credentialbroker-control-provider-names-type-and-pool-updates#task#9.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, 9 fixtures, 131 steps, 72 passed, 59 mismatched, score 55.0%, 22 divergence clusters.

Cause 1 — credentialbroker-control-pool-tag-and-page-size-limits#task#4, TagResource, expected 400 / actual 200 (divergence_key service=credentialbroker-control|TagResource|status=400->200|keys=$,$headers.x-amzn-errortype,status):
  status: expected 400, got 200
  $: empty_body (expected {'message': 'Tags are missing from request'}, got {})
  $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)

Cause 2 — credentialbroker-control-provider-names-type-and-pool-updates#task#9, UpdateCredentialProvider, 400/400 (divergence_key service=credentialbroker-control|UpdateCredentialProvider|status=400->400|keys=$.message,$.reason):
  $.message: value_mismatch (expected 'configuration must specify apiKeyConfiguration for an API key credential provider.', got 'An update cannot change the provider type')
  $.reason: value_mismatch (expected 'UNSUPPORTED_CONFIGURATION', got 'IMMUTABLE_FIELD_CHANGE')

## Steps to Reproduce
1. Cause 1 — replay fixture credentialbroker-control-pool-tag-and-page-size-limits, step task#4: POST /TagResource with a valid pool resourceArn and tags = {} (an empty map). The response must be HTTP 400 with an x-amzn-errortype header naming ValidationException and a body whose message is exactly "Tags are missing from request", and no tag state may change; the emulator currently answers 200 with an empty body.
2. Cause 2 — replay credentialbroker-control-provider-names-type-and-pool-updates, step task#9: create an API_KEY credential provider, wait for READY, then POST /UpdateCredentialProvider for it with providerConfigurationInput set to the oauthConfiguration member. The 400 body must report reason "UNSUPPORTED_CONFIGURATION" and the message "configuration must specify apiKeyConfiguration for an API key credential provider." (member name and provider-type wording taken from the stored provider), not reason IMMUTABLE_FIELD_CHANGE with "An update cannot change the provider type".
3. Confirm by re-replaying simparity-wire-aws-v1 and checking that both divergence keys above are gone.
