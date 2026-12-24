Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ds__secretsmanager.update-hybrid-ad-with-neither-update-rejected-while-a-secret-only-update-passes
Issue-Key: ds__secretsmanager.update-hybrid-ad-with-neither-update-rejected-while-a-secret-only-update-passes|run#11|AssertionError|assert empty == (
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.directoryservice#DirectoryService_20150416 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 7d4df423a1d9583c90b56f6658fd098638406a82

# ds: UpdateHybridAD with neither update refuses with an emulator-authored sentence instead of AWS's 'Unable to update directory %s.' message

> _Note: this issue was identified against the code base at commit `7d4df423a1d9583c90b56f6658fd098638406a82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateHybridAD

## Description
Cause 1 of 1: UpdateHybridAD's no-update refusal carries a message the emulator wrote itself.

AWS: UpdateHybridAD(DirectoryId=...) with neither HybridAdministratorAccountUpdate nor SelfManagedInstancesSettings is refused BEFORE the directory lookup — the refusal is reached even for a DirectoryId that matches the pattern but names no directory. Smithy (com.amazonaws.directoryservice#UpdateHybridAD): DirectoryId is @required with pattern ^d-[0-9a-f]{10}$, HybridAdministratorAccountUpdate and SelfManagedInstancesSettings are both optional, and the modeled errors include InvalidParameterException (client, 400) and DirectoryDoesNotExistException (client, 400); the model states no cross-member requirement, so this is recorded behavior only for the message. Recorded behavior: HTTP 400, Code 'InvalidParameterException', Message 'Unable to update directory %s. Please provide the required Secret ARN or instance updates.' followed by the ' : RequestId: <uuid>' tail every ds error carries. The whole sentence is fixed text as AWS emits it — AWS leaves the '%s' placeholder unsubstituted in this one, so '%s' is part of the fixed text, not a value from the request; the only variable part of the response is the trailing request id. The ordering is also a requirement and the emulator gets it right: a secret-only update (HybridAdministratorAccountUpdate={'SecretArn': ...} with no SelfManagedInstancesSettings) is a COMPLETE request and proceeds to the lookup, answering DirectoryDoesNotExistException "Directory: '<directory-id>' does not exist." with the id taken from the request.

Emulator: HTTP 400 with the right Code, 'InvalidParameterException', but Message 'You must provide at least one update to HybridAdministratorAccountUpdate or SelfManagedInstancesSettings.' — a sentence AWS never emits, naming the two input members instead of AWS's 'Unable to update directory %s. Please provide the required Secret ARN or instance updates.'

Why: a client that surfaces, logs or matches the service's refusal text — a console, a CLI wrapper, or a test that asserts the documented refusal sentence — sees different prose from the emulator than from AWS, so message-keyed handling and golden-output comparisons diverge even though the error class agrees. This is the same defect class as the already-open issue 20261128T090000Z-directory-service-createhybridad-secret-refusal-sentence-is-emulator-authored.md, which covers CreateHybridAD's secret refusals and does NOT cover UpdateHybridAD's no-update refusal.

Fix: the UpdateHybridAD handler's request validation in the directoryservice service — the no-update guard must carry AWS's fixed sentence verbatim (placeholder included) with Code InvalidParameterException.

Traces: ds__secretsmanager.update-hybrid-ad-with-neither-update-rejected-while-a-secret-only-update-passes.

## Evidence
Check: ds__secretsmanager.update-hybrid-ad-with-neither-update-rejected-while-a-secret-only-update-passes
Request: UpdateHybridAD(DirectoryId="d-9c3e71a04b")  — pattern-valid, names no directory, and carries neither update member.

Expected (AWS): HTTP 400
  Error.Code    = "InvalidParameterException"
  Error.Message = "Unable to update directory %s. Please provide the required Secret ARN or instance updates."
                  (fixed text exactly as AWS emits it, '%s' included; the check strips only the ' : RequestId: <uuid>' tail)

Actual (emulator): HTTP 400
  Error.Code    = "InvalidParameterException"
  Error.Message = "You must provide at least one update to HybridAdministratorAccountUpdate or SelfManagedInstancesSettings."

AssertionError raised by the check:
  AssertionError: an update naming neither the secret nor instances gave ('InvalidParameterException', 'You must provide at least one update to HybridAdministratorAccountUpdate or SelfManagedInstancesSettings.')

The surrounding assertions pass, so only the message diverges: the secret-only update (HybridAdministratorAccountUpdate={'SecretArn': <arn>}) correctly reaches the lookup and answers DirectoryDoesNotExistException "Directory: 'd-9c3e71a04b' does not exist.", and the referenced secret's versions are left untouched ({<version-id>: ['AWSCURRENT']}).

Smithy: UpdateHybridAD input {DirectoryId @required ^d-[0-9a-f]{10}$, HybridAdministratorAccountUpdate, SelfManagedInstancesSettings}; errors include InvalidParameterException (400) and DirectoryDoesNotExistException (400).

## Steps to Reproduce
1. Create a Secrets Manager secret holding customerAdAdminDomainUsername / customerAdAdminDomainPassword (only needed for the control leg).
2. Call ds.UpdateHybridAD(DirectoryId="d-9c3e71a04b") with no HybridAdministratorAccountUpdate and no SelfManagedInstancesSettings.
3. Read the ClientError's Error.Code / Error.Message: the code is InvalidParameterException as AWS, but the message is the emulator-authored 'You must provide at least one update to ...' instead of AWS's 'Unable to update directory %s. Please provide the required Secret ARN or instance updates.'
4. Re-replay ds__secretsmanager.update-hybrid-ad-with-neither-update-rejected-while-a-secret-only-update-passes to confirm.
