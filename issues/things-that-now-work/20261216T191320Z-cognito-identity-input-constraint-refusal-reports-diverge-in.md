Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-identity-getid-account-id-length-bounds
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-identity-getid-account-id-length-bounds cognito-identity-getid-identity-pool-id-length-bounds getid-login-value-length-edge cognito-identity-merge-developer-provider-name-length-bound cognito-identity-unlink-developer-provider-name-length-edge cognito-identity-update-pool-name-length-bounds cogid-unlink-logins-to-remove-entry-length-edges
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity|GetId|4xx->4xx|$.message
Issue-Key: cognito-identity|MergeDeveloperIdentities|4xx->4xx|$.message
Issue-Key: cognito-identity|UnlinkDeveloperIdentity|4xx->4xx|$.message
Issue-Key: cognito-identity|UpdateIdentityPool|4xx->4xx|$.message
Issue-Key: cognito-identity|UnlinkIdentity|4xx->4xx|$.__type
Issue-Key: cognito-identity|UnlinkIdentity|4xx->4xx|$.message
Issue-Key: cognito-identity|UnlinkIdentity|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: 5b411c503ca19d77b54204d59fa91b59c7bbfe7d

# cognito-identity: input-constraint refusal reports diverge in violation order, error class and message text

> _Note: this issue was identified against the code base at commit `5b411c503ca19d77b54204d59fa91b59c7bbfe7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetId

## Description
This issue bundles THREE distinct net-new root causes in the cognito-identity request-refusal (constraint-report) path, all reached by replaying simparity-wire-aws-v1 against the emulator built from this checkout. All three must be fixed and re-replayed before closing. Common shape: the emulator refuses the request with the right HTTP status but reports it with the wrong violation ORDER, the wrong ERROR CLASS, or the wrong MESSAGE TEXT, so a client reading the refusal is told something AWS never said. Related but NOT covering: the open issue 20261210T152424Z-cognito-identity-6-net-new-root-causes-modeled.md covers constraints that are not enforced at all and one dropped second violation on SetIdentityPoolRoles.Roles; the causes below are about the ORDER/CLASS/TEXT of refusals the emulator does emit, and none of its replay keys are the ones listed here.

=== Cause 1 of 3: the counted validation envelope emits the @length sentence before the @pattern sentence, where AWS emits @pattern first ===
AWS: Smithy (services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice/smithy-model/com-amazonaws-cognitoidentity-awscognitoidentityservice.json): GetId.AccountId -> AccountId @length {min:1,max:15} @pattern ^\d+$; MergeDeveloperIdentities.DeveloperProviderName and UnlinkDeveloperIdentity.DeveloperProviderName -> DeveloperProviderName @length {min:1,max:128} @pattern ^[\w._-]+$; UpdateIdentityPool.IdentityPoolName -> IdentityPoolName @length {min:1,max:128} @pattern ^[\w\s+=,.@-]+$. An empty string violates BOTH the pattern and the length-min constraint on the same member, and AWS reports both in one HTTP 400 ValidationException envelope with the PATTERN violation FIRST:
  2 validation errors detected: Value '<rejected value>' at '<wire member name>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern, rendered unanchored>; Value '<rejected value>' at '<member>' failed to satisfy constraint: Member must have length greater than or equal to <min>
Fixed text of this message class: the 'N validation errors detected: ' prefix with N = the number of violations, the frame "Value '" ... "' at '" ... "' failed to satisfy constraint: " per violation, the '; ' join, the sentence 'Member must satisfy regular expression pattern: ' and the sentence 'Member must have length greater than or equal to '. Variable parts, all taken from the request and the model: N, the rejected value, the wire member name ('accountId', 'developerProviderName', 'identityPoolName'), the modeled pattern and the modeled bound. The ORDER of the two sentences is part of the fixed text: pattern first, length second.
Emulator: the same four requests answer HTTP 400 ValidationException with the same two sentences in the OPPOSITE order - the length sentence first and the pattern sentence second - so $.message differs on every one of them even though status, __type and the constraint set are right.
Why: the message is the only machine-readable detail of a framework constraint refusal; clients, SDK test suites and operator tooling that assert on, diff, or parse the first reported violation (the one a user is told to fix first) read a different violation here than against AWS, and any golden-file or contract assertion on the envelope fails.
Fix: the shared constraint-report builder used by the cognito-identity input-validation layer - when one member violates several constraints, emit the violation sentences in AWS's order (pattern before length) rather than in the order the validator happens to evaluate them.
Traces: cognito-identity-getid-account-id-length-bounds#task#5 (GetId, also affects cognito-identity-getid-identity-pool-id-length-bounds#task#6 and getid-login-value-length-edge#task#4), cognito-identity-merge-developer-provider-name-length-bound#task#5 (MergeDeveloperIdentities), cognito-identity-unlink-developer-provider-name-length-edge#task#4 (UnlinkDeveloperIdentity), cognito-identity-update-pool-name-length-bounds#task#4 (UpdateIdentityPool).

=== Cause 2 of 3: UnlinkIdentity rejects a LoginsToRemove entry that is exactly at the modeled maximum length, instead of answering InvalidParameterException for the unknown provider ===
AWS: Smithy: UnlinkIdentity.LoginsToRemove targets LoginsList, whose member targets IdentityProviderName @length {min:1,max:128}; modeled errors include InvalidParameterException (client, 'Thrown for missing or bad input parameter(s)'). An entry whose length is exactly the modeled maximum SATISFIES the length constraint, so the request passes admission and is refused further in by the provider check: HTTP 400 with __type / x-amzn-errortype = InvalidParameterException and the message, whose text is entirely fixed with no variable part, 'Please provide a valid public provider'.
Emulator: answers HTTP 400 with __type = ValidationException and the length envelope "1 validation error detected: Value '[<entry>]' at 'loginsToRemove' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]" - i.e. it treats a value AT the bound as over the bound (an inclusive/exclusive off-by-one on the list-member length check) and never reaches the provider check. x-amzn-errortype diverges with the type.
Why: the two classes have opposite remediations - ValidationException means 'shorten the provider name', InvalidParameterException means 'this provider is not a valid public provider for this identity'. A client keyed on the error code truncates a provider name that was never too long and is refused again, and nothing ever tells it the provider itself is the problem. Any provider name of exactly the maximum length is unusable against the emulator.
Fix: the UnlinkIdentity input-validation path for LoginsToRemove - make the LoginsList member length check inclusive of the modeled max (and min) so a conforming entry proceeds to the provider check, which must answer 400 InvalidParameterException 'Please provide a valid public provider'.
Traces: cogid-unlink-logins-to-remove-entry-length-edges#task#10 (and #task#11).

=== Cause 3 of 3: for a genuinely over-length LoginsToRemove entry the ValidationException message text does not match AWS's list-member envelope ===
AWS: Smithy: same member as cause 2 (LoginsList member IdentityProviderName @length 1..128). For an entry that really does exceed the maximum, AWS answers HTTP 400 ValidationException with the LIST-member framing:
  1 validation error detected: Value '[<entry>]' at 'loginsToRemove' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]
Fixed text: the count prefix, the frame "Value '" ... "' at '" ... "' failed to satisfy constraint: ", the list-member sentence 'Member must satisfy constraint: [' with the two bound sentences joined by ', ' and the closing ']'. Variable parts: the rendered list value (the list is rendered in square brackets with its entries), the wire member name 'loginsToRemove' and the two modeled bounds (128 / 1).
Emulator: answers HTTP 400 ValidationException (status and type correct) but with a different $.message for the same single violation - the only diverging key in the cluster is $.message. (The actual text was truncated in the replay report at the length of the probe value; Hypothesis: the emulator renders the offending ENTRY rather than the bracketed list, or substitutes a different constraint sentence for the list-member frame.)
Why: as in cause 1, the envelope is the contract for a constraint refusal; a client or test that matches AWS's list-member envelope does not match the emulator's, and an operator cannot tell from the message which member and which bound were violated in the way AWS states it.
Fix: the shared constraint-report builder's rendering of LIST member violations in the UnlinkIdentity validation path - render the value as the bracketed list, name the member 'loginsToRemove', and use the 'Member must satisfy constraint: [<max sentence>, <min sentence>]' frame.
Traces: cogid-unlink-logins-to-remove-entry-length-edges#task#12 (and #task#13).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: trace_set_id=simparity-wire-aws-v1, emulator_up=true, bootstrap_signal=false, 121 fixtures replayed, 965 steps, 922 passed, 43 mismatched, 0 errored, 0 blocked, score 95.5%, 22 divergence clusters. Every cluster below is net-new (stub_path empty, owned_by empty).

Cause 1 - cognito-identity-getid-account-id-length-bounds#task#5, GetId, 400 vs 400, 3 affected steps (also cognito-identity-getid-identity-pool-id-length-bounds#task#6, getid-login-value-length-edge#task#4):
  $.message: value_mismatch
    expected: "2 validation errors detected: Value '' at 'accountId' failed to satisfy constraint: Member must satisfy regular expression pattern: \\d+; Value '' at 'accountId' failed to satisfy constraint: Member must have length greater than or equal to 1"
    actual:   "2 validation errors detected: Value '' at 'accountId' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'accountId' failed to satisfy constraint: Member must satisfy regular expression pattern: \\d+"
  Same inversion, same operation-independent builder:
  cognito-identity-merge-developer-provider-name-length-bound#task#5, MergeDeveloperIdentities: expected pattern sentence ([\\w._-]+) then the length-min sentence at 'developerProviderName'; actual length-min then pattern.
  cognito-identity-unlink-developer-provider-name-length-edge#task#4, UnlinkDeveloperIdentity: identical inversion at 'developerProviderName'.
  cognito-identity-update-pool-name-length-bounds#task#4, UpdateIdentityPool: identical inversion at 'identityPoolName' (pattern [\\w\\s+=,.@-]+).
  (the empty-string probe value is the per-run input; the requirement is the sentence ORDER and the fixed frame.)

Cause 2 - cogid-unlink-logins-to-remove-entry-length-edges#task#10, UnlinkIdentity, 400 vs 400, 2 affected steps (#task#10, #task#11):
  $.__type: value_mismatch (expected 'InvalidParameterException', got 'ValidationException')
  $.message: value_mismatch (expected 'Please provide a valid public provider', got "1 validation error detected: Value '[login.example.com/wwww...]' at 'loginsToRemove' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]")
  $headers.x-amzn-errortype: shape_mismatch (expected the shaped error type, got 'ValidationException:')
  The probe entry here is at the modeled bound, so AWS admits it and refuses on the provider; the emulator refuses it as over-length.

Cause 3 - cogid-unlink-logins-to-remove-entry-length-edges#task#12, UnlinkIdentity, 400 vs 400, 2 affected steps (#task#12, #task#13):
  $.message: value_mismatch - expected "1 validation error detected: Value '[login.example.com/w...]' at 'loginsToRemove' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"; the emulator's text differs (the recorded/actual strings are truncated in the replay report by the length of the probe value). Status 400 and __type ValidationException both match; $.message is the only diverging key.

Model basis (services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice/smithy-model/com-amazonaws-cognitoidentity-awscognitoidentityservice.json): GetId.AccountId -> AccountId @length 1..15 @pattern ^\\d+$; DeveloperProviderName @length 1..128 @pattern ^[\\w._-]+$; IdentityPoolName @length 1..128 @pattern ^[\\w\\s+=,.@-]+$; UnlinkIdentity.LoginsToRemove -> LoginsList, member IdentityProviderName @length 1..128; UnlinkIdentity errors include InvalidParameterException (client, 400).

## Steps to Reproduce
1. git clone the repo, boot the emulator built from it, and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus) - all three causes reproduce as mismatched steps.
2. Cause 1: with client-side parameter validation disabled, call GetId(IdentityPoolId=<valid pool>, AccountId='') -> expect HTTP 400 ValidationException whose message lists the 'Member must satisfy regular expression pattern: \\d+' sentence FIRST and 'Member must have length greater than or equal to 1' second; observe the two sentences inverted. Fixture cognito-identity-getid-account-id-length-bounds, step task#5. Repeat with MergeDeveloperIdentities(DeveloperProviderName='') [cognito-identity-merge-developer-provider-name-length-bound#task#5], UnlinkDeveloperIdentity(DeveloperProviderName='') [cognito-identity-unlink-developer-provider-name-length-edge#task#4] and UpdateIdentityPool(IdentityPoolName='') [cognito-identity-update-pool-name-length-bounds#task#4] - same inversion.
3. Cause 2: create a pool and an identity, then UnlinkIdentity(IdentityId=<id>, Logins={...}, LoginsToRemove=['<provider name of exactly 128 characters>']) -> expect HTTP 400 InvalidParameterException 'Please provide a valid public provider'; observe HTTP 400 ValidationException with the loginsToRemove length envelope. Fixture cogid-unlink-logins-to-remove-entry-length-edges, step task#10.
4. Cause 3: same call with a LoginsToRemove entry LONGER than 128 characters -> expect HTTP 400 ValidationException with the bracketed-list envelope "1 validation error detected: Value '[<entry>]' at 'loginsToRemove' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"; observe a differently worded message. Fixture cogid-unlink-logins-to-remove-entry-length-edges, step task#12.
