Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: signer.start-signing-job-canceled-profile-rejected signer.start-signing-job-unknown-profile-rejected
Issue-Shape-Id: com.amazonaws.signer#WallabyService
Issue-Key: signer.start-signing-job-canceled-profile-rejected|run#24|AssertionError|assert code == "ValidationException", (
Issue-Key: signer.start-signing-job-unknown-profile-rejected|run#21|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.signer#WallabyService
Issue-Trace-Services: com.amazonaws.signer#WallabyService
Issue-Commit: 05aaaa0122cf385abf4ffa6548c83633477a5e21

# signer StartSigningJob refusals diverge: 2 causes — a Canceled profile is answered ResourceNotFoundException instead of ValidationException, and the unknown-profile message is reworded

> _Note: this issue was identified against the code base at commit `05aaaa0122cf385abf4ffa6548c83633477a5e21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSigningJob

## Description
StartSigningJob's two refusal classes are both served with text (and, in one case, an error code) that is not what AWS answers. A client that branches on the error code, or that matches the message, cannot tell a Canceled profile from an absent one.

Cause 1 of 2: StartSigningJob on a Canceled signing profile is answered ResourceNotFoundException instead of ValidationException.
  AWS:      Smithy (com.amazonaws.signer#StartSigningJob) models both ResourceNotFoundException (httpError 404) and ValidationException (httpError 400). A profile that exists but whose status is Canceled is NOT absent, so AWS refuses the job with 400 ValidationException and the message `Signing profile with name: <profileName> is in state Canceled` — fixed text `Signing profile with name: ` ... ` is in state Canceled`, with <profileName> taken verbatim from the request's profileName member. Recorded behavior confirms the 400/ValidationException classification for this class.
  Emulator: answers ResourceNotFoundException with the message `Signing profile <profileName> is Canceled and cannot perform new signing jobs` — the wrong error shape (hence the wrong HTTP status) and a message whose fixed text is invented.
  Why:      a client distinguishing "profile gone" from "profile retired" branches on the code: on AWS a Canceled profile is a validation failure the caller can fix by using an Active profile, while ResourceNotFoundException tells the caller the profile does not exist at all and makes it recreate or re-resolve a profile that is in fact still there. Retry/SDK error-classification layers also treat the two codes differently.
  Fix:      the signer StartSigningJob handler's profile-state gate — it must reach the modelled ValidationException shape (400) for a non-Active profile and word the sentence from the crate's refusal text, rather than reusing the not-found path.
  Traces:   signer.start-signing-job-canceled-profile-rejected (the check also asserts that after the refusal GetSigningProfile still reads Canceled and that nothing was written under the destination prefix).

Cause 2 of 2: StartSigningJob on a profile that was never created answers the right code with the wrong message.
  AWS:      404 ResourceNotFoundException with the message `profile with name <profileName> does not exist` — fixed text `profile with name ` ... ` does not exist`, lower-case, with <profileName> taken from the request's profileName member. Recorded behavior only for the exact wording; the code/status is the modelled ResourceNotFoundException (httpError 404).
  Emulator: same code, but the message is `Signing profile <profileName> not found`.
  Why:      the error message is part of the contract for this refusal class; a client (or a log/alarm pattern, or a test fixture) that matches AWS's sentence sees no match and reports an unknown failure instead of "this profile does not exist".
  Fix:      the signer StartSigningJob handler's profile-lookup refusal text.
  Traces:   signer.start-signing-job-unknown-profile-rejected.

## Evidence
Cause 1 — signer.start-signing-job-canceled-profile-rejected:
  expected: code 'ValidationException' (HTTP 400), message 'Signing profile with name: <profileName> is in state Canceled'
  actual:   AssertionError: StartSigningJob on a Canceled profile answered 'ResourceNotFoundException': 'Signing profile sim2real_gone_58f0af2d32e7 is Canceled and cannot perform new signing jobs'
  (sim2real_gone_58f0af2d32e7 is the per-run profile name from the request; only the fixed text and the substitution point are the requirement.)

Cause 2 — signer.start-signing-job-unknown-profile-rejected:
  expected: message 'profile with name <profileName> does not exist'
  actual:   AssertionError: expected message 'profile with name sim2real_absent_c90565ba7c40 does not exist', got 'Signing profile sim2real_absent_c90565ba7c40 not found'
  code was correct (ResourceNotFoundException); only the message diverges.

## Steps to Reproduce
Cause 1:
1. PutSigningProfile profileName=<p-retired> platformId=AWSLambda-SHA384-ECDSA; PutSigningProfile profileName=<p-active> likewise.
2. CancelSigningProfile profileName=<p-retired>.
3. Create a versioned source bucket and a destination bucket; PutObject a zip at bundle/function.zip and keep its VersionId.
4. StartSigningJob source={s3:{bucketName:<src>,key:bundle/function.zip,version:<v>}} destination={s3:{bucketName:<dst>,prefix:refused/}} profileName=<p-retired> clientRequestToken=<tok>.
5. Observe ResourceNotFoundException / 'Signing profile <p-retired> is Canceled and cannot perform new signing jobs'; AWS answers 400 ValidationException / 'Signing profile with name: <p-retired> is in state Canceled'.

Cause 2:
1. Same bucket/object setup.
2. StartSigningJob with profileName=<never-created-name>.
3. Observe ResourceNotFoundException with 'Signing profile <name> not found'; AWS's message is 'profile with name <name> does not exist'.
