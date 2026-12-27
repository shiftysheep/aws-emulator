Issue-Source: trace-sweep-divergence
Issue-Trace: cip-chal-mfa-setup-required
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cip-chal-mfa-setup-required cognito-idp-user-pool-domain-duplicate-error cognito-idp-user-pool-domain-errors
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|InitiateAuth|2xx->2xx|$.ChallengeParameters.USERNAME
Issue-Key: cognito-idp|CreateUserPoolDomain|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 8ea09e8b01f5c1298b423be34f176852d7a4a917

# cognito-idp: 2 net-new causes — InitiateAuth MFA_SETUP challenge parameters carry an extra USERNAME, and the duplicate-domain CreateUserPoolDomain refusal uses the wrong sentence

> _Note: this issue was identified against the code base at commit `8ea09e8b01f5c1298b423be34f176852d7a4a917`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiateAuth

## Description
Two independent cognito-idp defects surfaced by the wire corpus; neither is covered by an open issue. Both must be closed before this issue is submitted.

Cause 1 of 2: InitiateAuth's MFA_SETUP challenge response publishes a ChallengeParameters entry AWS does not send.
  AWS: Smithy: InitiateAuth -> InitiateAuthResponse.ChallengeParameters (target ChallengeParametersType, a string->string map); the model places no required keys in it, so the key set is recorded behavior only. The recording shows that when InitiateAuth answers 200 with the MFA_SETUP challenge, ChallengeParameters does NOT contain a USERNAME entry — the challenge parameter set for this challenge carries only the keys AWS emits for MFA setup, and the caller's user identity is not echoed back in it.
  Emulator: answers 200 (status matches) but adds a USERNAME key to ChallengeParameters whose value is the username of the account being challenged (in the recording, the probe user created by the fixture). Replay: "$.ChallengeParameters.USERNAME: extra (expected None, got '<username>')".
  Why: a client that enumerates ChallengeParameters — hosted-UI style flows, or any SDK/SRP helper that treats the map as the authoritative set of inputs for the next RespondToAuthChallenge — sees a parameter AWS never sends. Code keyed on presence ("if USERNAME in ChallengeParameters") takes a branch that cannot be taken against AWS, and a client echoing the whole map back finds its request shaped differently than the one AWS's flow produces. It also leaks the resolved username into a response AWS keeps free of it.
  Fix: the InitiateAuth handler's challenge-response construction — the code that assembles ChallengeParameters for the MFA_SETUP challenge should emit only the keys AWS emits for that challenge and must not inject the resolved USERNAME.
  Traces: cip-chal-mfa-setup-required#task#7.

Cause 2 of 2: the duplicate-domain CreateUserPoolDomain refusal carries the wrong message sentence.
  AWS: Smithy: CreateUserPoolDomain input Domain (DomainType, @length 1..63, @pattern ^[a-z0-9](?:[a-z0-9\\-]{0,61}[a-z0-9])?$) and modelled error InvalidParameterException (httpError 400). The model does not state the wording, so the message is recorded behavior only: creating a domain prefix that is already associated with some other user pool is refused with HTTP 400 and the message 'Domain already associated with another user pool.' That whole sentence is FIXED text — it has no variable parts; AWS names neither the requested prefix nor the owning pool id in it. The error code/__type the recording carries matched the emulator and is not at issue; only the sentence diverges.
  Emulator: answers 400 with the same error type but the message 'Domain already exists.' Replay: "$.message: value_mismatch (expected 'Domain already associated with another user pool.', got 'Domain already exists.')". The emulator's sentence also mis-describes the condition: the prefix is not merely taken, it is taken by a DIFFERENT pool, which is what AWS's wording tells the caller.
  Why: the message is part of the contract. A client (or operator runbook, or a test asserting on the refusal) that matches AWS's sentence to distinguish 'this prefix belongs to another pool' from other 400s matches nothing, and the surfaced diagnostic tells a user the prefix 'exists' without saying it is owned elsewhere — the fact that determines whether they can recover by deleting their own domain or must choose a new prefix.
  Fix: the CreateUserPoolDomain handler's duplicate-prefix validation path — the branch that raises the already-associated refusal should carry AWS's sentence. Related but distinct open issues touch neighbouring domain refusals and do NOT cover this one: 20261224T205945Z-cognito-idp-2-net-new-causes-the-absent.md (absent-domain DeleteUserPoolDomain refusal + DescribeUserPoolDomain CloudFrontDistribution) and 20261225T213114Z-cognito-idp-2-net-new-causes-the-cross.md (cross-pool DeleteUserPoolDomain refusal).
  Traces: cognito-idp-user-pool-domain-duplicate-error#task#4, cognito-idp-user-pool-domain-errors#task#4.

## Evidence
Cause 1 — fixture cip-chal-mfa-setup-required step task#7, InitiateAuth, expected 200 / actual 200:
  expected: ChallengeParameters has no USERNAME key
  actual:   $.ChallengeParameters.USERNAME present, set to the challenged account's username
  replay detail: "$.ChallengeParameters.USERNAME: extra (expected None, got 'sim2real-probe-cipchal-user-7f7f344a')" (the value itself is a per-run generated name, not a requirement; the requirement is that the key is absent)

Cause 2 — fixture cognito-idp-user-pool-domain-duplicate-error step task#4 (also cognito-idp-user-pool-domain-errors#task#4), CreateUserPoolDomain, expected 400 / actual 400:
  expected message: 'Domain already associated with another user pool.'
  actual message:   'Domain already exists.'
  error type and HTTP status matched; only $.message diverged.

## Steps to Reproduce
Cause 1: create a user pool and client configured so that sign-in yields the MFA_SETUP challenge, then call InitiateAuth for that user. Inspect the 200 response's ChallengeParameters map — the emulator includes a USERNAME entry AWS omits. Replay fixture cip-chal-mfa-setup-required, step task#7.

Cause 2: create user pool A and call CreateUserPoolDomain with prefix P for it; then create a second user pool B and call CreateUserPoolDomain with the same prefix P for B. The second call is refused 400; compare $.message against AWS's 'Domain already associated with another user pool.' Replay fixtures cognito-idp-user-pool-domain-duplicate-error step task#4 and cognito-idp-user-pool-domain-errors step task#4.
