Issue-Source: trace-sweep-divergence
Issue-Trace: credentialbroker-control-pool-rename-and-tag-lifecycle
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: credentialbroker-control-pool-rename-and-tag-lifecycle credentialbroker-control-provider-names-type-and-pool-updates
Issue-Shape-Id: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|2xx->5xx|$.createdAt
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|2xx->5xx|$.credentialProviderPoolArn
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|2xx->5xx|$.credentialProviderPoolId
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|2xx->5xx|$.encryptionConfiguration
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|2xx->5xx|$.name
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|2xx->5xx|$.status
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|2xx->5xx|$.updatedAt
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|2xx->5xx|$headers.content-type
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|2xx->5xx|status
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|4xx->5xx|$.message
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|4xx->5xx|$headers.content-type
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|4xx->5xx|$headers.x-amzn-errortype
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|4xx->5xx|status
Issue-Key: credentialbroker-control|UpdateCredentialProvider|4xx->5xx|$.message
Issue-Key: credentialbroker-control|UpdateCredentialProvider|4xx->5xx|$.reason
Issue-Key: credentialbroker-control|UpdateCredentialProvider|4xx->5xx|$headers.content-type
Issue-Key: credentialbroker-control|UpdateCredentialProvider|4xx->5xx|$headers.x-amzn-errortype
Issue-Key: credentialbroker-control|UpdateCredentialProvider|4xx->5xx|status
Issue-Key: credentialbroker-control|UpdateCredentialProvider|2xx->5xx|$.createdAt
Issue-Key: credentialbroker-control|UpdateCredentialProvider|2xx->5xx|$.credentialProviderArn
Issue-Key: credentialbroker-control|UpdateCredentialProvider|2xx->5xx|$.credentialProviderId
Issue-Key: credentialbroker-control|UpdateCredentialProvider|2xx->5xx|$.credentialProviderPoolId
Issue-Key: credentialbroker-control|UpdateCredentialProvider|2xx->5xx|$.name
Issue-Key: credentialbroker-control|UpdateCredentialProvider|2xx->5xx|$.providerConfiguration
Issue-Key: credentialbroker-control|UpdateCredentialProvider|2xx->5xx|$.providerType
Issue-Key: credentialbroker-control|UpdateCredentialProvider|2xx->5xx|$.status
Issue-Key: credentialbroker-control|UpdateCredentialProvider|2xx->5xx|$.updatedAt
Issue-Key: credentialbroker-control|UpdateCredentialProvider|2xx->5xx|$headers.content-type
Issue-Key: credentialbroker-control|UpdateCredentialProvider|2xx->5xx|status
Issue-Key: credentialbroker-control|GetCredentialProviderPool|2xx->2xx|$.createdAt
Issue-Key: credentialbroker-control|GetCredentialProviderPool|2xx->2xx|$.encryptionConfiguration
Issue-Key: credentialbroker-control|GetCredentialProviderPool|2xx->2xx|$.name
Issue-Key: credentialbroker-control|GetCredentialProviderPool|2xx->2xx|$.updatedAt
Issue-Finder-Service: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Trace-Services: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Commit: 07804ab69080caee43ef01ed3930b00bf10ecb9b

# credentialbroker-control: UpdateCredentialProviderPool and UpdateCredentialProvider are unroutable and answer 500 AmbiguousService

> _Note: this issue was identified against the code base at commit `07804ab69080caee43ef01ed3930b00bf10ecb9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateCredentialProviderPool, UpdateCredentialProvider

## Description
ONE root cause with FIVE net-new wire bindings: both Update operations of the CredentialBroker Control plane are unreachable, and the corpus records four distinct requests that must be served or refused with a modeled error but are instead answered with HTTP 500 and the non-AWS error code 'AmbiguousService'; the fifth binding is the state consequence (the rename never happens). FIVE bindings must be re-replayed before this issue is submitted.

=== Cause 1 of 1: every Update* request is answered 500 'AmbiguousService' instead of reaching the operation ===
AWS: Smithy: UpdateCredentialProviderPool (POST /UpdateCredentialProviderPool, success 202) and UpdateCredentialProvider (POST /UpdateCredentialProvider, success 202) are both bound to AWSTesseraControlPlane (sdkId 'CredentialBroker Control', restJson1). Each is documented as a partial, asynchronous update: "only provided fields are modified; omitted fields are left unchanged". Their modeled errors are ConflictException (409), ResourceNotFoundException (404), ServiceQuotaExceededException (402, pool only) and the service-common ValidationException (400) — whose ValidationExceptionReason declares UNSUPPORTED_CONFIGURATION ("Every field is individually valid, but the service does not support this combination") and IMMUTABLE_FIELD_CHANGE ("The update tried to change a field that is fixed once the resource is created, such as its vendor or its provider type"). The corpus records four concrete expectations:
  (a) a pool rename -> HTTP 202 with credentialProviderPoolArn, credentialProviderPoolId, name = the new name, status 'UPDATING', encryptionConfiguration, createdAt/updatedAt, content-type application/json;
  (b) a pool rename to a name that violates PoolName's @pattern ^[a-zA-Z0-9_.-]{1,128}$ -> HTTP 400 ValidationException, message "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]{1,128}";
  (c) an UpdateCredentialProvider whose configuration does not match the provider's API_KEY type -> HTTP 400 ValidationException, reason UNSUPPORTED_CONFIGURATION, message "configuration must specify apiKeyConfiguration for an API key credential provider." (fixed text; the variable part is the configuration member name the provider's type requires);
  (d) a valid provider rename -> HTTP 202 with the provider ARN/ids, the new name, providerType API_KEY, the resolved providerConfiguration and createdAt/updatedAt.
Emulator: all four are answered with HTTP 500, content-type application/x-amz-json-1.1 (not restJson1's application/json), x-amzn-errortype 'AmbiguousService', and the message "2 emulated services all claim requests for 'credentialbroker': credentialbroker, credentialbroker; the request is rejected rather than served by an arbitrary one". No modeled member of either response is emitted, and no modeled error is emitted. The state consequence is visible in the same fixture: a later GetCredentialProviderPool still reports the pool's ORIGINAL name, because the rename never reached any handler.
Why: two modeled operations are entirely unreachable — a client cannot rename a pool or a provider, cannot repoint a provider's secret, and cannot observe the modeled refusal of a configuration that does not match the provider type. Worse, the failure is reported as a server-side 500 with an error code no AWS client models, so SDK retry policy treats it as transient and retries it to exhaustion, and the envelope is a different protocol's (x-amz-json-1.1) than the service's restJson1.
Fix: wire both operations into the service's operation table (hand-author the two handlers; the checkout's src/ops/SKIPPED_STUBS.md records them as modeled-but-unwired because of a Unit-valued union member, which the Unit unions already written out for this service cover), so a request reaches the handler at all. Separately, the service's can_handle/route resolution must disambiguate the two CredentialBroker planes by their own endpoint prefix rather than by the signing name 'credentialbroker' they share, so an unroutable request is answered in this service's own restJson1 envelope instead of as a 500 AmbiguousService.
Note: the open BEHAVIORAL issue 20261217T110308Z-credentialbroker-control-8-net-new-causes-every-shared.md describes this same routing defect as its cause 8, but carries no wire replay keys; the five fixture/step bindings here are net-new and gate this fix on the wire corpus.
Traces: credentialbroker-control-pool-rename-and-tag-lifecycle#task#3 (expectation a; cluster also covers credentialbroker-control-provider-names-type-and-pool-updates#task#6), credentialbroker-control-pool-rename-and-tag-lifecycle#task#5 (expectation b), credentialbroker-control-provider-names-type-and-pool-updates#task#9 (expectation c), credentialbroker-control-provider-names-type-and-pool-updates#task#11 (expectation d), and credentialbroker-control-pool-rename-and-tag-lifecycle#task#4 (the pool still reads back under its old name).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 9 fixtures, 131 steps, score 23.7%).

(a) credentialbroker-control-pool-rename-and-tag-lifecycle#task#3, UpdateCredentialProviderPool, expected 202 / actual 500:
  $.credentialProviderPoolArn, $.credentialProviderPoolId, $.name ('<new pool name>'), $.status ('UPDATING'), $.encryptionConfiguration ({'serviceManaged': {}}), $.createdAt, $.updatedAt: all missing
  $headers.content-type: expected 'application/json', got 'application/x-amz-json-1.1'
  same cluster: credentialbroker-control-provider-names-type-and-pool-updates#task#6

(b) credentialbroker-control-pool-rename-and-tag-lifecycle#task#5, UpdateCredentialProviderPool, expected 400 / actual 500:
  $.message: expected "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]{1,128}", got "2 emulated services all claim requests for 'credentialbroker': credentialbroker, credentialbroker; the request is rejected rather than served by an arbitrary one"
  $headers.x-amzn-errortype: got 'AmbiguousService'
  $headers.content-type: expected 'application/json', got 'application/x-amz-json-1.1'

(c) credentialbroker-control-provider-names-type-and-pool-updates#task#9, UpdateCredentialProvider, expected 400 / actual 500:
  $.message: expected 'configuration must specify apiKeyConfiguration for an API key credential provider.', got the same AmbiguousService sentence
  $.reason: missing (expected 'UNSUPPORTED_CONFIGURATION')
  $headers.x-amzn-errortype: got 'AmbiguousService'

(d) credentialbroker-control-provider-names-type-and-pool-updates#task#11, UpdateCredentialProvider, expected 202 / actual 500:
  $.credentialProviderArn, $.credentialProviderId, $.credentialProviderPoolId, $.name, $.providerConfiguration, $.providerType ('API_KEY'), $.status, $.createdAt, $.updatedAt: all missing
  $headers.content-type: expected 'application/json', got 'application/x-amz-json-1.1'

(e) credentialbroker-control-pool-rename-and-tag-lifecycle#task#4, GetCredentialProviderPool, 200/200:
  $.name: expected the renamed pool name, got the pool's original name — the rename in (a) never took effect
  same cluster: credentialbroker-control-pool-rename-and-tag-lifecycle#task#6, credentialbroker-control-provider-names-type-and-pool-updates#task#7

## Steps to Reproduce
1. Replay fixture credentialbroker-control-pool-rename-and-tag-lifecycle: create a pool, wait for READY, then POST /UpdateCredentialProviderPool with a new valid name (step task#3). Expect 202 with status 'UPDATING' and the new name; today it answers 500 with x-amzn-errortype 'AmbiguousService'.
2. Same fixture, step task#4: POST /GetCredentialProviderPool and confirm the name is the renamed one.
3. Same fixture, step task#5: POST /UpdateCredentialProviderPool with a name containing a character outside ^[a-zA-Z0-9_.-]{1,128}$; expect 400 ValidationException with the constraint message.
4. Replay fixture credentialbroker-control-provider-names-type-and-pool-updates, step task#9: POST /UpdateCredentialProvider for an API_KEY provider with a configuration that is not apiKeyConfiguration; expect 400 ValidationException, reason UNSUPPORTED_CONFIGURATION.
5. Same fixture, step task#11: POST /UpdateCredentialProvider renaming the provider; expect 202 with the new name and the resolved providerConfiguration.
