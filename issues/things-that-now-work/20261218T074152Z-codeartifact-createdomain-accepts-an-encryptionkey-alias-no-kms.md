Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-create-domain-encryption-key-length-bound
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-create-domain-encryption-key-length-bound
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|CreateDomain|4xx->2xx|$.message
Issue-Key: codeartifact|CreateDomain|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: codeartifact|CreateDomain|4xx->2xx|status
Issue-Key: codeartifact|DescribeDomain|4xx->2xx|$.message
Issue-Key: codeartifact|DescribeDomain|4xx->2xx|$.resourceId
Issue-Key: codeartifact|DescribeDomain|4xx->2xx|$.resourceType
Issue-Key: codeartifact|DescribeDomain|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: codeartifact|DescribeDomain|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: 37f7a89afeadd8b2e570b01f5eba226a3fcf03d8

# codeartifact CreateDomain accepts an encryptionKey alias no KMS key matches and the domain becomes readable

> _Note: this issue was identified against the code base at commit `37f7a89afeadd8b2e570b01f5eba226a3fcf03d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
CreateDomain never resolves the customer encryptionKey it is handed, so a request AWS refuses 400 is answered 200 and the domain is persisted; the later read of that domain then answers 200 where AWS answers 404. Two causes - the accepted write and the read that observes the state it should never have created - each with its own fixture step to re-replay.

Cause 1 of 2: CreateDomain with an encryptionKey that passes input validation but names no KMS key.
AWS: Smithy CreateDomain http POST /v1/domain (success code 200); input member 'encryptionKey' targets Arn (@length min 1, max 1011, @pattern ^\S+$) and is NOT required; modeled errors include ValidationException (httpError 400) and ResourceNotFoundException (httpError 404). A key alias within those bounds therefore passes input validation, and AWS then resolves it against KMS and refuses the create with HTTP 400 and the message 'KMS key not found: <encryptionKey>' - fixed text 'KMS key not found: ' plus the encryptionKey value taken verbatim from the request - and the x-amzn-errortype header for that error shape. No domain is created.
Emulator: answers HTTP 200 with a DomainDescription, with no $.message and no x-amzn-errortype, and stores the domain; the KMS key is never resolved.
Why: a client that expects an unusable encryption key to be rejected at create time gets a domain it believes is encrypted with a key that does not exist - the failure is silently deferred, and error-handling paths written against AWS (catch the 400, fall back to the AWS-managed key) are never exercised.
Fix: the CreateDomain handler's encryption-key resolution in the codeartifact crate: after input validation, the encryptionKey must be resolved and an unresolvable one refused with the 400 ValidationException envelope above instead of being stored.
Traces: codeartifact-create-domain-encryption-key-length-bound#task#2.

Cause 2 of 2: DescribeDomain for the domain that create should have refused.
AWS: Smithy DescribeDomain http GET /v1/domain, errors include ResourceNotFoundException (httpError 404). Because the create was refused, the domain does not exist and the read is refused 404 with the ResourceNotFoundException body: message "Domain not found. Domain '<domain>' owned by account '<account>' does not exist." - fixed text 'Domain not found. Domain ' / "' owned by account '" / "' does not exist." with the domain name from the request and the owning account id from the request/caller - plus resourceId = the domain name, resourceType = 'domain', and the error-type header.
Emulator: answers HTTP 200 with the domain it wrongly created - no message, no resourceId, no resourceType, no x-amzn-errortype.
Why: the emulator presents a domain AWS never created as an existing resource, so a client's existence check succeeds where it must fail and subsequent repository/package work proceeds against a domain real AWS does not have.
Fix: consequential on cause 1 (the state must never be written); the DescribeDomain not-found path itself already renders the right envelope for a domain that was never created, so fixing the create closes this read.
Traces: codeartifact-create-domain-encryption-key-length-bound#task#5.

No open issue carries these replay keys: the replay marked neither step owned. The open behavioral issue 20261216T233841Z-codeartifact-kms-6-net-new-causes-createdomain-never.md describes CreateDomain not validating the customer key against KMS for missing/disabled/pending-deletion keys; it is grounded in behavioral checks, not in these fixture steps, and does not carry this wire pointer.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout.

1) CreateDomain - fixture codeartifact-create-domain-encryption-key-length-bound, step task#2:
   status: expected 400, got 200
   $.message: missing (expected 'KMS key not found: <encryptionKey>', recorded with a ~1000-character alias/kkkk... value, got None)
   $headers.x-amzn-errortype: missing (expected the shaped error type, got None)
   divergence_key: service=codeartifact|CreateDomain|status=400->200|keys=$.message,$headers.x-amzn-errortype,status

2) DescribeDomain - same fixture, step task#5:
   status: expected 404, got 200
   $.message: missing (expected "Domain not found. Domain '<domain>' owned by account '<account>' does not exist." - recorded as domain 'sim2real-probe-cakeylim-9e9842d8', account '000000000000' - got None)
   $.resourceId: missing (expected the domain name, got None)
   $.resourceType: missing (expected 'domain', got None)
   $headers.x-amzn-errortype: missing (expected the shaped error type, got None)
   divergence_key: service=codeartifact|DescribeDomain|status=404->200|keys=$.message,$.resourceId,$.resourceType,$headers.x-amzn-errortype,status

The recorded domain name, account id and the particular alias string fill the message templates; they are not part of the requirement.

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Replay codeartifact-create-domain-encryption-key-length-bound step task#2: CreateDomain with an encryptionKey inside Arn's 1..1011 length and ^\S+$ pattern that names no KMS key (a long alias/... value). The emulator answers 200 and creates the domain; AWS answers 400 with 'KMS key not found: <encryptionKey>'.
3. Replay step task#5 of the same fixture: DescribeDomain for that domain. The emulator answers 200 with the domain; AWS answers 404 ResourceNotFoundException with resourceType 'domain'.
4. Compare status, $.message, $.resourceId, $.resourceType and the x-amzn-errortype header of both steps against the recording.
