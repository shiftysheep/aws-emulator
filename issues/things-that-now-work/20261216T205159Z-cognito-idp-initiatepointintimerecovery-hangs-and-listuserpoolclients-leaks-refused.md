Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-point-in-time-recovery-cancel-then-restore
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-point-in-time-recovery-cancel-then-restore cognito-idp-create-user-pool-client-validation-refusals
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|$
Issue-Key: cognito-idp|InitiatePointInTimeRecovery|0->None|status
Issue-Key: cognito-idp|ListUserPoolClients|2xx->2xx|$.UserPoolClients[*].ClientName
Issue-Related: 20261216T191428Z-cognito-idp-createuserpool-and-createuserpoolclient-accept-invalid-parameters.md
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 4994a2068d92ca0f75317aaf1a75d01b67bbb2b3

# cognito-idp InitiatePointInTimeRecovery hangs and ListUserPoolClients leaks refused-create clients (2 causes)

> _Note: this issue was identified against the code base at commit `4994a2068d92ca0f75317aaf1a75d01b67bbb2b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiatePointInTimeRecovery

## Description
Two net-new causes on cognito-idp, both found by replaying the wire corpus simparity-wire-aws-v1. Cause 1 is an operation that never answers at all; cause 2 is a list path whose first page is contaminated by app clients AWS refuses to create.

Cause 1 of 2: InitiatePointInTimeRecovery never produces a response — the call hangs until the fixture's whole time budget is spent.
AWS: Smithy InitiatePointInTimeRecovery — input InitiatePointInTimeRecoveryRequest { UserPoolId (UserPoolIdType, @required, @length 1..55, @pattern ^[\w-]+_[0-9a-zA-Z]+$), RestoreTimestamp (DateType, @required, timestamp) }, output InitiatePointInTimeRecoveryResponse { Restoration: RestorationType }; modelled errors ConcurrentModificationException (400), InvalidParameterException (400), LimitExceededException (400), OperationNotEnabledException (400), FeatureUnavailableInTierException (403), NotAuthorizedException (403), ResourceNotFoundException (404), TooManyRequestsException (429), InternalErrorException (500). The operation is a normal synchronous AWS JSON 1.1 call: every request is answered with exactly one HTTP response — 200 carrying Restoration, or one of the modelled errors with its __type, x-amzn-errortype header and that error class's message. Recorded behavior: the recorded step for this request completes and carries a response; nothing in the model or the recording makes this call long-polling or open-ended.
Emulator: the request is accepted and then never answered. The replay records no status at all for the step (actual status None) and the detail is '$: fixture budget 600s spent' — the single call consumed the fixture's entire 600 s budget, so the recovery-cancel and restore steps that follow it in the fixture never ran.
Why: a client calling InitiatePointInTimeRecovery blocks until its own socket/SDK timeout instead of getting either a Restoration or a modelled refusal. No error branch is reachable (there is no status and no __type to switch on), retries pile up on an open request, and any workflow that initiates then cancels/restores a point-in-time recovery stalls permanently rather than failing fast.
Fix: the InitiatePointInTimeRecovery handler in the cognito-idp service crate — the operation must complete and emit a response (200 with Restoration, or the applicable modelled error such as OperationNotEnabledException/ResourceNotFoundException for a pool with recovery not enabled or absent) instead of awaiting something that never resolves.
Traces: cognito-idp-point-in-time-recovery-cancel-then-restore#task#4.

Cause 2 of 2: ListUserPoolClients' first entry is an app client whose ClientName AWS refused, and four further refused-create clients are listed with it.
AWS: Smithy CreateUserPoolClient.ClientName -> ClientNameType, @required, @length 1..128, @pattern ^[\w\s+=,.@-]+$, with modelled error InvalidParameterException (client, httpError 400); a ClientName outside that character class is refused with 400 and the framework validation message (fixed text "<n> validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>", whose count, rejected value, lowerCamel member name 'clientName' and echoed pattern come from the request and the model). Consequently — recorded behavior only for the list itself — once those creates are refused the pool contains only the one legitimately created client, and ListUserPoolClients (Smithy: output UserPoolClients, paginated on NextToken/MaxResults) returns exactly that one entry: UserPoolClients[0].ClientName is the name that was accepted and there are no further entries.
Emulator: returns five entries. UserPoolClients[0].ClientName is the name AWS refused (the CJK name from the refused create) instead of the accepted client's name, and UserPoolClients[1..4] are extra entries that exist only because the refused creates were honoured. The ClientId values are per-run generated ids and are not themselves a requirement — the requirement is that only clients AWS accepted appear, in AWS's order, and that element 0's ClientName is the accepted name.
Why: a caller that creates a client and then reads the pool's client inventory gets a different client at index 0 than AWS returns, and its reconciliation/cleanup logic operates on phantom clients that AWS never created.
Fix: CreateUserPoolClient's input validation in the cognito-idp handler (the ClientName @length/@pattern check must run before the client is inserted into state); ListUserPoolClients needs no separate change once the create is refused.
Related: open issue 20261216T191428Z-cognito-idp-createuserpool-and-createuserpoolclient-accept-invalid-parameters.md covers the create-path refusals and the ClientId drift on this same fixture, but its replay keys do not carry this cluster's key ($.UserPoolClients[0].ClientName), so the replay reports this cluster as unowned and it must be closed explicitly.
Traces: cognito-idp-create-user-pool-client-validation-refusals#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200; 3982 steps, 151 mismatched):
- InitiatePointInTimeRecovery (cognito-idp-point-in-time-recovery-cancel-then-restore#task#4, verdict mismatch, divergence_key 'service=cognito-idp|InitiatePointInTimeRecovery|status=0->None|keys=$,status'): actual_status null — 'status: expected , got None' and '$: fixture budget 600s spent (expected None, got None)'. The emulator returned no HTTP response at all; the one call exhausted the fixture's 600 s budget. Smithy: InitiatePointInTimeRecovery -> InitiatePointInTimeRecoveryResponse{Restoration}, errors ConcurrentModificationException/InvalidParameterException/LimitExceededException/OperationNotEnabledException (400), FeatureUnavailableInTierException/NotAuthorizedException (403), ResourceNotFoundException (404), TooManyRequestsException (429), InternalErrorException (500) — all of which are HTTP responses.
- ListUserPoolClients (cognito-idp-create-user-pool-client-validation-refusals#task#8, verdict mismatch, expected 200, got 200, owned_by []): $.UserPoolClients[0].ClientName value_mismatch (expected the accepted client name, got the CJK name AWS refused); $.UserPoolClients[0].ClientId value_mismatch (per-run id, reported for context only); $.UserPoolClients[1], [2], [3], [4] extra (expected None). Smithy: CreateUserPoolClient.ClientName @pattern ^[\w\s+=,.@-]+$ @length 1..128, error InvalidParameterException (httpError 400).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it, then replay the wire corpus simparity-wire-aws-v1.
2. Cause 1: replay fixture cognito-idp-point-in-time-recovery-cancel-then-restore and watch step task#4 — InitiatePointInTimeRecovery against the pool created earlier in the fixture. The call never returns; the step burns the fixture's 600 s budget and the following cancel/restore steps never execute. Expected: a single response — 200 with Restoration, or one of the modelled errors.
3. Cause 2: replay fixture cognito-idp-create-user-pool-client-validation-refusals. Steps task#2..task#5 issue CreateUserPoolClient with a ClientName outside ^[\w\s+=,.@-]+$ (a CJK name) — the emulator answers 200 instead of 400 InvalidParameterException. Step task#7 creates one valid client. Step task#8 then calls ListUserPoolClients: the emulator returns five clients with the refused-name client at index 0, where AWS returns only the single accepted client.
