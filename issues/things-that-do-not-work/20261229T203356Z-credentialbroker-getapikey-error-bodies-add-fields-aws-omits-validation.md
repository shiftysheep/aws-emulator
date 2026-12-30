Issue-Source: trace-sweep-divergence
Issue-Trace: credentialbroker-get-api-key-provider-arn-id-charset
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: credentialbroker-get-api-key-provider-arn-id-charset
Issue-Shape-Id: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Key: credentialbroker|GetApiKey|4xx->4xx|$.message
Issue-Key: credentialbroker|GetApiKey|4xx->4xx|$.resourceId
Issue-Key: credentialbroker|GetApiKey|4xx->4xx|$.resourceType
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Trace-Services: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: 1c1c9d0721c2b0b1e1629cb76d20c6683c756531

# GetApiKey error bodies add fields AWS omits: validation message echoes the ARN, not-found echoes resourceId/resourceType

> _Note: this issue was identified against the code base at commit `1c1c9d0721c2b0b1e1629cb76d20c6683c756531`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApiKey

## Description
GetApiKey's two client-error paths both serialize MORE detail than AWS does: the ValidationException message interpolates the rejected credentialProviderArn, and the ResourceNotFoundException body populates the optional resourceId/resourceType members. Both causes are in the same service and the same operation's error-serialization path, so they are filed together; a fixer must close BOTH before submitting.

Cause 1 of 2: ValidationException message for a malformed credentialProviderArn states the submitted ARN.
AWS: GetApiKey.credentialProviderArn is required and constrained by @pattern ^arn:(aws|aws-us-gov|aws-cn|aws-iso|aws-iso-b|aws-iso-e|aws-iso-f|aws-eusc):credentialbroker:[a-z0-9-]{1,64}:[0-9]{12}:credentialproviderpool/[a-z0-9]{1,64}/credentialprovider/[a-z0-9]{1,64}$ (Smithy: operation GetApiKey, input member credentialProviderArn, target shape CredentialProviderArn); a violation is the modeled ValidationException with httpError 400. Recorded behavior only for the message text: for this member AWS emits the value-eliding form of the constraint-violation message, i.e. the fixed text "1 validation error detected: Value at '" + the member path + "' failed to satisfy constraint: Member must satisfy regular expression pattern: " + the pattern (without the ^/$ anchors). The only variable parts are the member path taken from the request's rejected member and the pattern taken from the model; the rejected VALUE is deliberately not part of the message.
Emulator: returns the correct 400 but builds the other form of the message, inserting the submitted ARN between "Value" and "at": "1 validation error detected: Value '<submitted credentialProviderArn>' at 'credentialProviderArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws|...):credentialbroker:[a-z0-9-]{1,64}:[0-9]{12}:credentialproviderpool/[a-z0-9]{1,64}/credentialprovider/[a-z0-9]{1,64}". Only $.message diverges; the status and the error code match.
Why: a client that asserts on, logs, or diffs the refusal message gets text AWS never produces, and the refusal body now carries back the caller-supplied credential-provider ARN — an identifier the real service withholds from its validation refusals (the same withholding fault already filed for StartOAuthSession in open issue 20261229T024627Z-credentialbroker-startoauthsession-error-response.md, which does NOT cover GetApiKey).
Fix: the GetApiKey input-validation/refusal-message construction for credentialProviderArn — emit the value-eliding "Value at '<member>'" template rather than the value-interpolating one.
Traces: credentialbroker-get-api-key-provider-arn-id-charset#task#1 (expected 400, actual 400, $.message value_mismatch).

Cause 2 of 2: ResourceNotFoundException for an unknown credential provider populates resourceId and resourceType.
AWS: once the ARN satisfies the pattern but names no existing provider, GetApiKey fails with the modeled ResourceNotFoundException, httpError 404 (Smithy: GetApiKey errors include ResourceNotFoundException; shape members are a required message plus OPTIONAL resourceId and resourceType). Recorded behavior only for which members are populated: AWS's GetApiKey not-found body carries the message alone and omits resourceId and resourceType entirely.
Emulator: returns the correct 404 and error code but additionally serializes $.resourceId with the request's credential-provider ARN and $.resourceType with the literal resource-type token for a credential provider ("credentialprovider"), where the recording has neither key.
Why: a client that treats the presence of resourceId/resourceType as meaningful — branching on it, or re-echoing it — behaves differently against the emulator than against AWS, and the 404 body again repeats the caller's provider ARN that the real service leaves out.
Fix: the GetApiKey not-found error construction/serializer — leave the optional resourceId and resourceType members unset for this operation rather than filling them from the request.
Traces: credentialbroker-get-api-key-provider-arn-id-charset#task#2 (expected 404, actual 404, $.resourceId and $.resourceType type_mismatch — expected None).

## Evidence
Replay of fixture credentialbroker-get-api-key-provider-arn-id-charset (trace set simparity-wire-aws-v1), 2 of 16 steps mismatched, score 87.5%.

Step task#1 — GetApiKey with a credentialProviderArn whose provider-id segment contains an uppercase character (pattern requires [a-z0-9]{1,64}). Expected status 400, actual status 400. Divergence on $.message (value_mismatch):
  expected: "1 validation error detected: Value at 'credentialProviderArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws|aws-us-gov|aws-cn|aws-iso|aws-iso-b|aws-iso-e|aws-iso-f|aws-eusc):credentialbroker:[a-z0-9-]{1,64}:[0-9]{12}:credentialproviderpool/[a-z0-9]{1,64}/credentialprovider/[a-z0-9]{1,64}"
  actual:   "1 validation error detected: Value '<the submitted ARN>' at 'credentialProviderArn' failed to satisfy constraint: Member must satisfy regular expression pattern: <same pattern>"
Fixed text = "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: "; variable parts = the member path (credentialProviderArn) from the request and the pattern from the model. The ARN string in the actual message is a per-run value from the request and must not appear at all.

Step task#2 — GetApiKey with the same ARN lowercased, naming a provider that does not exist. Expected status 404, actual status 404. Divergences:
  $.resourceId: expected absent (None), actual the request's credential-provider ARN
  $.resourceType: expected absent (None), actual "credentialprovider"
The specific ARN/pool/provider ids in the recording are per-run values; the requirement is that both keys are absent.

Smithy consulted: operation GetApiKey (input credentialProviderArn required, @pattern as above; errors AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400), shapes ValidationException (required message + required reason), ResourceNotFoundException (required message, optional resourceId, optional resourceType), CredentialProviderArn (@pattern).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay wire fixture credentialbroker-get-api-key-provider-arn-id-charset from trace set simparity-wire-aws-v1.
3. Cause 1 (step task#1): POST /GetApiKey with {"credentialProviderArn": "arn:aws:credentialbroker:<region>:<12-digit-account>:credentialproviderpool/<poolid>/credentialprovider/<ProviderId with an uppercase letter>"}. Observe HTTP 400 ValidationException whose message is "1 validation error detected: Value '<the ARN>' at 'credentialProviderArn' failed to satisfy constraint: ..." instead of the recorded value-eliding "1 validation error detected: Value at 'credentialProviderArn' failed to satisfy constraint: ...".
4. Cause 2 (step task#2): POST /GetApiKey with the same ARN lowercased so it satisfies the pattern but names no existing credential provider. Observe HTTP 404 ResourceNotFoundException whose JSON body contains "resourceId" (the submitted ARN) and "resourceType": "credentialprovider"; AWS's recorded body carries only "message".
5. Compare each response body against the fixture's recorded response for that step.
