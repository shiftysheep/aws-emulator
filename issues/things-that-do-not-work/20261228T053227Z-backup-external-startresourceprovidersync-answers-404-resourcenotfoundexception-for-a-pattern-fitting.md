Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns
Issue-Shape-Id: com.amazonaws.backupexternal#BackupExternal
Issue-Key: backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns|run#41|AssertionError|assert got == malformed, f"{op} on a pattern-fitting ARN AWS never issued answered {got!r}"
Issue-Finder-Service: com.amazonaws.backupexternal#BackupExternal
Issue-Trace-Services: com.amazonaws.backupexternal#BackupExternal
Issue-Commit: 19c2242b81cbf21c9ba42574f759adc1f589bb9f

# StartResourceProviderSync answers 404 ResourceNotFoundException for a pattern-fitting resource-provider ARN AWS never issued, instead of 400 ValidationException 'Malformed resource ARN.'

> _Note: this issue was identified against the code base at commit `19c2242b81cbf21c9ba42574f759adc1f589bb9f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartResourceProviderSync

## Description
Cause 1 of 1: the ARN-label operations of this service admit any `Arn` that merely satisfies the coarse model @pattern straight into the store lookup, so an ARN that fits the pattern but is not a form the service could ever have issued is reported as an absent resource instead of as a malformed parameter. Failing check: backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns.

AWS: Smithy model services/service-com-amazonaws-backupexternal-backupexternal/smithy-model/com-amazonaws-backupexternal-backupexternal.json — StartResourceProviderSync is PUT /resources/providers/{Arn}/sync; `Arn` targets ResourceProviderArn, @required, @httpLabel, @length max 256, @pattern ^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:resource-provider:[a-z0-9-]{1,30}/[a-z0-9]{1,36}$. The operation models both ValidationException (errorKind client, httpError 400) and ResourceNotFoundException (errorKind client, httpError 404). Recorded behavior: an ARN built for this partition/region/account with a syntactically acceptable provider-type segment and an id segment that fits the pattern but is not an identifier the service issues (the check builds it as uuid4().hex, 32 lowercase hex characters with no dashes, while the service's own provider ids are dashed UUIDs that do not satisfy the pattern at all) is refused BEFORE any lookup with HTTP 400, error code ValidationException, and the message 'Malformed resource ARN.' — that message is entirely fixed text with no variable part: it names neither the offending value nor the member. AWS therefore separates two refusal classes on this label: (a) an ARN whose id breaks the model pattern gets the generic constraint message '1 validation error detected: Value at \'arn\' failed to satisfy constraint: Member must satisfy regular expression pattern: <the unanchored pattern above>' (400 ValidationException), and (b) an ARN that fits the pattern but is not an issuable service identifier gets 'Malformed resource ARN.' (400 ValidationException). A 404 is reserved for an ARN that IS of an issuable form and simply names nothing.

Emulator: StartResourceProviderSync answered HTTP 404, code ResourceNotFoundException, message 'Resource provider not found: vmware-vcenter/fa351a763d5f4c04be5f6a18efda1ab6' — the request's own type/id segments echoed after the fixed text 'Resource provider not found: '. The handler does no ARN admission check: it takes crate::state::request_region, then goes directly to store.resource_provider_mut(&region, &input.arn) and returns resource_provider_not_found(&input.arn) on any miss. The emulator's error channel for this operation cannot even express the correct outcome: its #[operation_error] extra_errors lists only ResourceNotFoundException, ConflictException and InternalServerException, so ValidationException is not admitted to StartResourceProviderSyncErrorModeled.

Why: a client cannot tell a bad request from an absent resource. A caller that assembles a provider ARN itself — wrong id form, hand-built id, an id copied from another service — is told the provider does not exist rather than that its input is invalid, so it takes the not-found branch: it re-creates a provider that already exists under the correctly-formed ARN, or treats a typo'd ARN as a completed sync/delete. It also breaks error-class handling: ValidationException is a non-retryable input fault the SDK surfaces as such, while a 404 is routinely treated as a benign 'not there yet' in polling and idempotency logic, so a permanently malformed ARN is retried forever.

Fix: input validation for StartResourceProviderSync, on the deserialize→validate leg ahead of the handler's store lookup. The `Arn` httpLabel must be admitted only when it is of a form this service issues (partition/service namespace/region/account segments plus a provider-type segment and a service-issued id), and anything that satisfies the @pattern yet is not issuable must be answered as ValidationException (400) with Message exactly 'Malformed resource ARN.'; ValidationException must be admitted to this operation's error enum as part of the fix. The same admission check belongs in the shared ARN-label validation layer, because StartResourceProviderAgentUpgrade (PUT /resources/providers/{Arn}/agent-upgrade), StartResourceProviderMigration (PUT /resources/providers/{Arn}/migrate) and DeleteResourceTarget (DELETE /resources/targets/{Arn}) take the same constrained label and the same two refusal classes; the check asserts the identical answer for all four but aborted on the first, so only StartResourceProviderSync is directly evidenced here. Related but distinct and NOT covered by it: open issue 20261227T123236Z-backup-external-getresourceprovider-accepts-a-malformed-resource-provider-arn-and.md, which covers GetResourceProvider with a PATTERN-VIOLATING ARN; this one is a different operation and the pattern-FITTING class.

Traces: behavioral check backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns (handler: services/service-com-amazonaws-backupexternal-backupexternal/src/ops/start_resource_provider_sync.rs, lookup at lines 153-159, error channel declared at lines 80-89).

## Evidence
Behavioral replay, check backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns (verdict=mismatch):

AssertionError: StartResourceProviderSync on a pattern-fitting ARN AWS never issued answered (404, 'ResourceNotFoundException', 'Resource provider not found: vmware-vcenter/fa351a763d5f4c04be5f6a18efda1ab6')

  expected: HTTP 400, Code 'ValidationException', Message 'Malformed resource ARN.' (fixed text in full; no variable part)
  actual:   HTTP 404, Code 'ResourceNotFoundException', Message 'Resource provider not found: <type>/<id>' where 'Resource provider not found: ' is the emulator's fixed text and '<type>/<id>' are the provider-type and id segments echoed from the request ARN (in this run 'vmware-vcenter/fa351a763d5f4c04be5f6a18efda1ab6'; those values are from the request, not part of any requirement).

The request ARN was arn:<partition>:backup-external:<region>:<account>:resource-provider:vmware-vcenter/<32 lowercase hex chars> — it satisfies ResourceProviderArn's @pattern and @length max 256, so this is not the pattern-violation class.

Model evidence: StartResourceProviderSync input Arn -> ResourceProviderArn {required, httpLabel, length max 256, pattern ^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:resource-provider:[a-z0-9-]{1,30}/[a-z0-9]{1,36}$}; errors include ValidationException (client, 400) and ResourceNotFoundException (client, 404); http PUT /resources/providers/{Arn}/sync, success 200.

Code evidence: src/ops/start_resource_provider_sync.rs performs no check on input.arn; line 154 calls store.resource_provider_mut(&region, &input.arn) and lines 155-158 return ResourceNotFoundException(resource_provider_not_found(&input.arn)) on any miss. ValidationException is absent from StartResourceProviderSyncErrorModeled (lines 80-89).

## Steps to Reproduce
1. Boot the emulator from this checkout and run the behavioral suite (simparity-behavioral-aws-v1).
2. Replay check backup-external.pending-appliance-refuses-unknown-nodes-and-unissued-provider-arns. It creates an IAM role and a PENDING appliance, then exercises the refusal classes.
3. Call StartResourceProviderSync with Arn = arn:<partition>:backup-external:<region>:<account>:resource-provider:vmware-vcenter/<32 lowercase hex chars> — an ARN that satisfies the ResourceProviderArn pattern but that the service never issued.
4. Observe HTTP 404 with code ResourceNotFoundException and Message 'Resource provider not found: vmware-vcenter/<id>'.
5. Expected: HTTP 400 with code ValidationException and Message exactly 'Malformed resource ARN.', with no store lookup performed.
6. For contrast, the same call with a dashed-UUID id (which breaks the model pattern) must answer 400 ValidationException with '1 validation error detected: Value at \'arn\' failed to satisfy constraint: Member must satisfy regular expression pattern: <unanchored ResourceProviderArn pattern>'.
