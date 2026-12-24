Issue-Source: trace-sweep-divergence
Issue-Trace: credentialbroker-get-api-key-from-referenced-secret
Issue-Step: setup#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: credentialbroker-get-api-key-from-referenced-secret
Issue-Shape-Id: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Key: credentialbroker-control|CreateCredentialProviderPool|2xx->2xx|$.createdAt
Issue-Key: credentialbroker-control|CreateCredentialProviderPool|2xx->2xx|$.encryptionConfiguration
Issue-Key: credentialbroker-control|CreateCredentialProviderPool|2xx->2xx|$.updatedAt
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->2xx|$.createdAt
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->2xx|$.updatedAt
Issue-Key: credentialbroker-control|GetCredentialProvider|4xx->2xx|$
Issue-Key: credentialbroker-control|GetCredentialProvider|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Trace-Services: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: 9769e7dc541502f973e8ebf07cfc5283b7fd807c

# credentialbroker-control: pool creates omit the default encryption configuration, lifecycle timestamps carry sub-second precision, and a provider delete never takes effect

> _Note: this issue was identified against the code base at commit `9769e7dc541502f973e8ebf07cfc5283b7fd807c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCredentialProviderPool

## Description
Three net-new causes on the AWSTesseraControlPlane (sdkId 'CredentialBroker Control', restJson1) pool/provider lifecycle, found replaying the wire corpus. THREE causes must be closed before this issue is submitted.

Cause 1 of 3: CreateCredentialProviderPool does not apply (or report) the pool's default encryption configuration.
  AWS: Smithy: CreateCredentialProviderPool -> CreateCredentialProviderPoolResponse.encryptionConfiguration, target EncryptionConfiguration, a union of {customerManaged: CustomerManagedEncryption, serviceManaged: Unit}; the operation documents that "The encryption configuration you set here governs every credential provider in the pool: a provider encrypts the credentials it caches under the pool's configuration unless it overrides that". A create that names no encryptionConfiguration still gets one — the recorded 202 response carries encryptionConfiguration = {"serviceManaged": {}} — i.e. the service resolves the omitted member to the service-managed variant and reports it back. The value is a resolved property of the pool, not a request echo.
  Emulator: the 202 response omits encryptionConfiguration entirely (replay: "$.encryptionConfiguration: missing (expected {'serviceManaged': {}}, got None)"). The store keeps whatever the request supplied verbatim (Option<EncryptionConfiguration>, None when omitted) and every response projects that Option straight out, so GetCredentialProviderPool and ListCredentialProviderPools omit it too for the whole life of the pool.
  Why: a client that reads pool.encryptionConfiguration to decide whether the pool is on a customer managed key or the service key gets a null union and cannot tell; SDKs that treat the member as always-present on a created pool see an unset union, and any later UpdateCredentialProviderPool round-trip that re-sends the read-back configuration sends nothing.
  Fix: the pool record's encryption state in the service's state module — resolve an omitted encryptionConfiguration to the serviceManaged variant when the pool is created, and report the resolved value from create/get/list, rather than projecting the request's Option.
  Traces: credentialbroker-get-api-key-from-referenced-secret#setup#2 (CreateCredentialProviderPool, 202).

Cause 2 of 3: createdAt/updatedAt are minted straight from the wall clock and serialized with full sub-second precision, which is not the form AWS reports.
  AWS: Smithy: CreateCredentialProviderPoolResponse.createdAt/updatedAt and CreateCredentialProviderResponse.createdAt/updatedAt both target smithy.api#Timestamp with no timestampFormat trait, so restJson1 serializes them as epoch-seconds numbers. Recorded behavior only: the fixture asserts these members on SHAPE, not on value, and the recorded shape does not admit what the emulator sends — so this is NOT a complaint about a per-run clock value, which the fixture deliberately does not assert. Hypothesis: AWS mints these lifecycle timestamps at whole-second granularity, so the recorded form is an epoch-seconds value without a long fractional tail.
  Emulator: both create responses carry a fractional epoch with the full nanosecond tail of SystemTime::now(), e.g. 1797504767.9039795 for createdAt and the identical value for updatedAt (replay: "$.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1797504767.9039795)" on the pool create, and the same pair on the provider create). The values come from ::aws_smithy_types::DateTime::from(self.created_at/updated_at) over a raw SystemTime::now() captured in the handler.
  Why: a client that round-trips the timestamp (storing it, re-sending it, or comparing it to a value AWS returned) sees a shape it never gets from AWS; language SDKs that parse epoch-seconds into second-granularity instants, and tests that compare serialized timestamps, diverge on every created pool and provider.
  Fix: timestamp minting/serialization for the pool and provider records in the service's state module (the create_output/get_output builders) — normalize the lifecycle instants to the granularity AWS reports before they are serialized.
  Traces: credentialbroker-get-api-key-from-referenced-secret#setup#2 (CreateCredentialProviderPool) and credentialbroker-get-api-key-from-referenced-secret#setup#4 (CreateCredentialProvider).

Cause 3 of 3: DeleteCredentialProvider does not delete — the provider is still readable, READY, forever.
  AWS: Smithy: DeleteCredentialProvider, POST /DeleteCredentialProvider, success 202, errors ConflictException/ResourceNotFoundException/ValidationException/...; it "Accepts an asynchronous request to delete a CredentialProvider of any provider type" and the provider "transitions to DELETING while asynchronous cleanup completes", after which GetCredentialProvider answers the modeled ResourceNotFoundException (HTTP 404, x-amzn-errortype ResourceNotFoundException). The recorded teardown polls GetCredentialProvider and expects it to settle to 404 with error code ResourceNotFoundException.
  Emulator: DeleteCredentialProvider is still an unimplemented scaffold stub (its handle body returns Scaffolded::not_implemented("DeleteCredentialProvider"), i.e. a 501), and the store has no provider-level removal at all: OwedChange::Removal is only ever scheduled for a POOL, and settle() only removes pools, never providers. GetCredentialProvider therefore keeps answering 200 with the provider record (status "READY") — replay polled 60 times and never saw ResourceNotFoundException ("status: expected 404, got 200 ... poll: error code None not in ['ResourceNotFoundException'] after 60 attempt(s)").
  Why: every client that deletes a provider and waits for the delete to land hangs or times out; the provider's name stays taken, so the pool cannot be re-populated with the same name, and a test or workflow that tears down what it created never converges.
  Fix: implement the DeleteCredentialProvider handler and the provider-removal half of the lifecycle in the service's state module — accept the delete (202, status DELETING), schedule the provider's own removal the way a pool delete schedules its removal, materialize it in settle(), and have the provider reads then answer 404 ResourceNotFoundException. Note: if a separate 'unimplemented scaffold stub' issue is opened for DeleteCredentialProvider, this cause is the observable wire consequence recorded by the corpus and must still be re-replayed here.
  Traces: credentialbroker-get-api-key-from-referenced-secret#teardown#8 (GetCredentialProvider poll).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, score 42.9%).

Cause 1 — fixture credentialbroker-get-api-key-from-referenced-secret, step setup#2, CreateCredentialProviderPool, status 202 expected / 202 actual:
  $.encryptionConfiguration: missing (expected {'serviceManaged': {}}, got None)

Cause 2 — same fixture, steps setup#2 (CreateCredentialProviderPool) and setup#4 (CreateCredentialProvider), both 202/202:
  $.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1797504767.9039795)
  $.updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1797504767.9039795)
  (setup#4: same two members, got 1797504771.9351141)
  The expected side is shape-asserted only: the recorded value is not the requirement, the serialized FORM is.

Cause 3 — same fixture, step teardown#8, GetCredentialProvider, expected 404 / actual 200:
  status: expected 404, got 200
  $: poll: error code None not in ['ResourceNotFoundException'] after 60 attempt(s) — the response body kept reporting the provider: {'credentialProviderId': 'cpr0000000000001', 'status': 'READY', 'providerType': 'API_KEY', ...}

Code read: services/service-com-amazonaws-credentialbrokercontrol-awstesseracontrolplane/src/ops/create_credential_provider_pool.rs:116-130 (request's encryption_configuration stored verbatim), src/state.rs:388-399 and :404-416 (create_output/get_output project the Option and build DateTime::from(SystemTime)), src/state.rs:488-504 (settle removes pools only; no provider removal), src/ops/delete_credential_provider.rs:191-209 (handler returns Scaffolded::not_implemented).

## Steps to Reproduce
1. Replay fixture credentialbroker-get-api-key-from-referenced-secret from trace set simparity-wire-aws-v1.
2. Cause 1: step setup#2 — POST /CreateCredentialProviderPool with a name and no encryptionConfiguration; the 202 body omits encryptionConfiguration instead of reporting {"serviceManaged": {}}.
3. Cause 2: steps setup#2 and setup#4 — inspect createdAt/updatedAt in the 202 bodies; they are fractional epoch values carrying the full wall-clock sub-second tail.
4. Cause 3: step teardown#8 — after the fixture's DeleteCredentialProvider, poll POST /GetCredentialProvider for the provider ARN; it answers 200 with status READY indefinitely instead of settling to 404 ResourceNotFoundException.
