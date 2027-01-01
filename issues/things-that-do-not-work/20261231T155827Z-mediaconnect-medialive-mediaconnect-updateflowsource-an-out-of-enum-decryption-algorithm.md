Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mediaconnect__medialive.flow-source-decryption-algorithm-outside-aes-set-rejected-on-a-medialive-fed-flow
Issue-Key: mediaconnect__medialive.flow-source-decryption-algorithm-outside-aes-set-rejected-on-a-medialive-fed-flow|run#43|AssertionError|assert message == "Validation failed:\nInvalid EncryptionAlgorithm", f"algorithm 'aes512' was refused with message {message!r}"
Issue-Finder-Service: com.amazonaws.mediaconnect#MediaConnect
Issue-Trace-Services: com.amazonaws.mediaconnect#MediaConnect com.amazonaws.medialive#MediaLive
Issue-Commit: 4fe393842c4fcb5eac47e2ac59919c1f2fce5500

# MediaConnect UpdateFlowSource: an out-of-enum Decryption.Algorithm is refused with detail "Invalid Algorithm" instead of AWS's "Invalid EncryptionAlgorithm"

> _Note: this issue was identified against the code base at commit `4fe393842c4fcb5eac47e2ac59919c1f2fce5500`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateFlowSource

## Description
One net-new root cause found replaying the behavioral suite; every other failing check in this run is marked OWNED by an already-filed issue and is excluded here. The failing check is listed by the suite under the heading `mediaconnect__medialive`, so that is this issue's service token; the defect itself lives in the MediaConnect emulator's UpdateFlowSource validation (MediaLive only supplies the surrounding fixture — the attached MediaLive input is unaffected and the check's MediaLive assertions were never reached).

=== Cause 1 of 1: the enum-rejection detail for Encryption/UpdateEncryption.Algorithm names the member, not AWS's "EncryptionAlgorithm" ===
AWS: Smithy model `services/service-com-amazonaws-mediaconnect-mediaconnect/smithy-model/com-amazonaws-mediaconnect-mediaconnect.json` — UpdateFlowSource takes `Decryption` targeting the request-only structure `UpdateEncryption`, whose `Algorithm` member (jsonName `algorithm`) targets the enum `com.amazonaws.mediaconnect#Algorithm` with exactly the values `aes128`, `aes192`, `aes256`; the same `Algorithm` enum is reached through `Encryption.Algorithm`. The operation models `BadRequestException` (HTTP 400) — "thrown if the request contains a semantic error. The precise meaning depends on the API, and is documented in the error message" — so the message is part of the contract clients read. Recorded behavior: a `Decryption.Algorithm` outside that three-value set (here `aes512`; botocore does not client-side validate enums, so the value reaches the wire) is refused with HTTP 400 / `BadRequestException` and the message `Validation failed:\nInvalid EncryptionAlgorithm`. That whole message is FIXED text — the envelope `Validation failed:\n` plus the detail `Invalid EncryptionAlgorithm`; AWS interpolates NO part of the request into it (the rejected value `aes512`, the flow ARN and the source ARN do not appear), so there are no variable parts to fill in.
Emulator: the HTTP status (400) and the error code (`BadRequestException`) are correct and the service refusal envelope is applied correctly, but the detail inside it names the Smithy member instead of AWS's term: the emulator answers `Validation failed:\nInvalid Algorithm`. Replay output: `AssertionError: algorithm 'aes512' was refused with message 'Validation failed:\nInvalid Algorithm'`. The remainder of the check (the source keeping its aes128 key after the refusal, then re-keying to aes192/aes256 while the MediaLive input stays DETACHED and the flow keeps its managed output) was never evaluated, because the run stops on this assertion — so this issue is grounded only in the message divergence; the later assertions are unverified, not passing.
Why: a client that branches on, matches or logs MediaConnect's documented refusal text sees a message AWS never emits for this error class. Because `BadRequestException` is a single code covering every semantic refusal of this operation, the detail string is the only thing distinguishing "the encryption algorithm is not one AWS supports" from any other bad-request cause, so distinguishing a bad algorithm from a bad key type, a bad role ARN or an unresolvable media-stream reference is impossible against the emulator. Note this is NOT the envelope defect already filed as `20261022T132818Z-mediaconnect-router-interface-union-payload-rejected-no-flow.md` Cause 6 (messages emitted with no `Validation failed:`/`Bad request:`/`Not found:` envelope at all): here the envelope is already right and only the detail word diverges, and this check carries no replay key in that issue.
Fix: the decryption/encryption validation on the UpdateFlowSource path — `services/service-com-amazonaws-mediaconnect-mediaconnect/src/ops/update_flow_source.rs` (its `bad_request` helper already routes details through `crate::state::validation_failed_message`) and whichever shared enum-rejection site supplies the detail for `UpdateEncryption.Algorithm` / `Encryption.Algorithm` (the generated schema in `src/ops/types.rs` or the central deserialize/validate walk). The detail for an out-of-set algorithm must be the literal `Invalid EncryptionAlgorithm`, and the same wording must be used wherever else this service validates an encryption algorithm (CreateFlow, AddFlowSources, AddFlowOutputs, UpdateFlowOutput, UpdateFlowEntitlement), so the rule is not fixed only on this one operation.
Traces: mediaconnect__medialive.flow-source-decryption-algorithm-outside-aes-set-rejected-on-a-medialive-fed-flow.

## Evidence
Replay report: mediaconnect__medialive 4/5 (80%), 1 failed (mismatch).

Check: mediaconnect__medialive.flow-source-decryption-algorithm-outside-aes-set-rejected-on-a-medialive-fed-flow

  request:  mediaconnect.update_flow_source(FlowArn=<flow arn>, SourceArn=<source arn>,
                Decryption={'Algorithm': 'aes512', 'KeyType': 'static-key',
                            'RoleArn': <mediaconnect key role arn>, 'SecretArn': <secret arn>})
  expected: HTTP 400, Error.Code 'BadRequestException', Error.Message 'Validation failed:\nInvalid EncryptionAlgorithm'
  actual:   HTTP 400, Error.Code 'BadRequestException', Error.Message 'Validation failed:\nInvalid Algorithm'

  assertion that failed (check line 310):
    assert message == "Validation failed:\nInvalid EncryptionAlgorithm", f"algorithm 'aes512' was refused with message {message!r}"
    AssertionError: algorithm 'aes512' was refused with message 'Validation failed:\nInvalid Algorithm'

  The preceding assertion on the error CODE (line 309, `assert code == "BadRequestException"`) passed, so status and code already match and only the message detail diverges.

Model evidence (smithy_query shape=Encryption,UpdateEncryption,Algorithm on services/service-com-amazonaws-mediaconnect-mediaconnect/smithy-model/com-amazonaws-mediaconnect-mediaconnect.json):
  com.amazonaws.mediaconnect#Algorithm = enum, values ["aes128", "aes192", "aes256"]
  Encryption.Algorithm -> Algorithm (jsonName "algorithm")
  UpdateEncryption.Algorithm -> Algorithm (jsonName "algorithm")
  UpdateFlowSource modeled client error: BadRequestException (HTTP 400)

## Steps to Reproduce
Boot the emulator and run the behavioral suite (run_behavioral_suite), or reproduce directly with a botocore mediaconnect client pointed at the emulator endpoint — no MediaLive input is needed to see the divergence:

1. secretsmanager.create_secret(Name=<unique>, SecretString=<32 hex bytes>) -> note the ARN.
2. iam.create_role(RoleName=<unique>, AssumeRolePolicyDocument=<trust for mediaconnect.amazonaws.com>) -> note the ARN; put_role_policy granting secretsmanager:GetSecretValue/DescribeSecret on that secret.
3. mc.create_flow(Name=<unique>, Source={'Name': 'contribution', 'Protocol': 'zixi-push', 'WhitelistCidr': '203.0.113.0/24', 'Decryption': {'Algorithm': 'aes128', 'KeyType': 'static-key', 'RoleArn': <role arn>, 'SecretArn': <secret arn>}}) -> note Flow.FlowArn and Flow.Source.SourceArn.
4. mc.update_flow_source(FlowArn=<flow arn>, SourceArn=<source arn>, Decryption={'Algorithm': 'aes512', 'KeyType': 'static-key', 'RoleArn': <role arn>, 'SecretArn': <secret arn>}).
5. Catch the ClientError and compare response['Error']['Message'] to 'Validation failed:\nInvalid EncryptionAlgorithm' -> the emulator returns 'Validation failed:\nInvalid Algorithm'.

The full check additionally attaches a MediaLive MEDIACONNECT input to the flow and, after the refusal, asserts the source still decrypts with aes128, the flow still lists exactly that input's managed output, the input still reads DETACHED and still lists only that flow, and that re-keying to aes192 then aes256 succeeds without detaching it — all unreached until the message is fixed.
