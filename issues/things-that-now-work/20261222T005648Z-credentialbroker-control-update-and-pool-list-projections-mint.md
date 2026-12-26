Issue-Source: trace-sweep-divergence
Issue-Trace: credentialbroker-control-pool-rename-and-tag-lifecycle
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: credentialbroker-control-pool-rename-and-tag-lifecycle credentialbroker-control-provider-names-type-and-pool-updates credentialbroker-control-credential-provider-pool-lifecycle credentialbroker-control-pool-name-length-and-charset-bounds credentialbroker-control-pool-tag-and-page-size-limits credentialbroker-control-pool-tag-lifecycle
Issue-Shape-Id: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|2xx->2xx|$.createdAt
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|2xx->2xx|$.encryptionConfiguration
Issue-Key: credentialbroker-control|UpdateCredentialProviderPool|2xx->2xx|$.updatedAt
Issue-Key: credentialbroker-control|ListCredentialProviderPools|2xx->2xx|$.items[*].createdAt
Issue-Key: credentialbroker-control|ListCredentialProviderPools|2xx->2xx|$.items[*].updatedAt
Issue-Key: credentialbroker-control|UpdateCredentialProvider|2xx->2xx|$.createdAt
Issue-Key: credentialbroker-control|UpdateCredentialProvider|2xx->2xx|$.updatedAt
Issue-Finder-Service: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Trace-Services: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Commit: e84de4d0232870c597d209c754debe3a70cb9415

# credentialbroker-control: update and pool-list projections mint sub-second timestamps and omit encryptionConfiguration

> _Note: this issue was identified against the code base at commit `e84de4d0232870c597d209c754debe3a70cb9415`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateCredentialProviderPool, ListCredentialProviderPools, UpdateCredentialProvider

## Description
THREE net-new root causes in how the CredentialBroker Control emulator (AWSTesseraControlPlane, restJson1) projects pool and provider records on the UPDATE and pool-LIST paths. Every affected step matched on status (202/200) — the divergence is in the body. All THREE causes must be closed before this issue is submitted.

Related, and NOT covering these: 20261217T142433Z-credentialbroker-control-pool-and-provider-projections-omit-encryptionconfiguration.md carries the GetCredentialProviderPool / GetCredentialProvider / ListCredentialProviders / CreateCredentialProvider keys, and 20261217T105943Z-credentialbroker-control-pool-creates-omit-the-default-encryption.md carries the create-pool keys. Neither carries the UpdateCredentialProviderPool, UpdateCredentialProvider or ListCredentialProviderPools replay keys below — the replay report attributes these three clusters to no open issue. 20261217T142433Z-credentialbroker-control-updatecredentialproviderpool-and-updatecredentialprovider-are-unroutable-and.md covered the updates being unroutable (500 AmbiguousService); they now route and answer 202, and these are the body defects that routing exposed.

=== Cause 1 of 3: UpdateCredentialProviderPool's 202 body omits encryptionConfiguration and reports sub-second lifecycle timestamps ===
AWS: Smithy: UpdateCredentialProviderPoolResponse.encryptionConfiguration targets EncryptionConfiguration, a union of {customerManaged, serviceManaged: Unit}; createdAt/updatedAt target smithy.api#Timestamp with no timestampFormat trait, so restJson1 serializes them as epoch-seconds numbers, and updatedAt is documented "When the pool was last modified. Equal to createdAt until the first successful update". A pool created without an encryptionConfiguration still HAS a resolved one: the recorded 202 reports encryptionConfiguration = {"serviceManaged": {}}. Recorded behavior only for the timestamp form: the fixture asserts createdAt/updatedAt on SHAPE ('<shaped-not-asserted>'), not on value — the per-run clock value is deliberately not asserted — and the recorded shape does not admit what the emulator sends. Hypothesis: the service mints lifecycle instants at whole-second granularity, so the recorded form is an epoch-seconds value with no long fractional tail.
Emulator: the update's 202 body omits the member entirely ($.encryptionConfiguration: missing, expected {'serviceManaged': {}}, got None) and carries a fractional epoch with the full sub-second tail of the system clock on both createdAt and updatedAt.
Why: a client that updates a pool's name and reads encryptionConfiguration back from the update response cannot tell whether the pool is on a customer-managed key or the service key, and a read-modify-write that re-sends the returned configuration sends nothing; a client that round-trips or compares the returned timestamps sees a serialized form AWS never produces.
Fix: the UpdateCredentialProviderPool response projection and the pool record's timestamp minting in the service's state module — resolve an omitted encryptionConfiguration to the serviceManaged variant on the stored record and project the resolved union, and normalize lifecycle instants to the granularity the service reports where the record is written, so every projection inherits it.
Traces: credentialbroker-control-pool-rename-and-tag-lifecycle#task#3 (cluster also covers credentialbroker-control-provider-names-type-and-pool-updates#task#6).

=== Cause 2 of 3: ListCredentialProviderPools summaries carry sub-second createdAt/updatedAt ===
AWS: Smithy: CredentialProviderPoolSummary.createdAt ("When the pool was created") and .updatedAt ("When the pool was last modified. Equal to createdAt until the first successful update") target smithy.api#Timestamp, serialized by restJson1 as epoch-seconds numbers. Recorded behavior only: the fixtures assert items[*].createdAt/updatedAt on SHAPE, not on value, and the recorded shape does not admit the emulator's value.
Emulator: every pool summary in the 200 body carries a fractional epoch with the system clock's full sub-second tail for both members.
Why: list and get must agree with each other and with AWS's serialized form; a client that pages pools and persists or compares the serialized timestamps diverges on every pool.
Fix: same timestamp normalization as Cause 1, applied where the pool record is created/updated so the list projection inherits it (service state module), not patched in the ListCredentialProviderPools handler alone.
Traces: credentialbroker-control-credential-provider-pool-lifecycle#task#4 (cluster also covers credentialbroker-control-pool-name-length-and-charset-bounds#task#5, credentialbroker-control-pool-tag-and-page-size-limits#task#13, credentialbroker-control-pool-tag-lifecycle#task#3, credentialbroker-control-provider-names-type-and-pool-updates#task#5).

=== Cause 3 of 3: UpdateCredentialProvider's 202 body carries sub-second createdAt/updatedAt ===
AWS: Smithy: UpdateCredentialProviderResponse.createdAt/updatedAt target smithy.api#Timestamp, no timestampFormat, restJson1 epoch-seconds. Recorded behavior only: shape-asserted, and the recorded shape does not admit the emulator's value.
Emulator: the provider-update 202 reports both members as fractional epochs with the full sub-second tail (createdAt inherited from the create, updatedAt from the update).
Why: the update response is what a client caches as the provider's new state; it must carry the same serialized timestamp form as AWS and as the service's own get/list.
Fix: the provider record's timestamp minting/normalization in the service's state module, shared by the create, update, get and list projections.
Traces: credentialbroker-control-provider-names-type-and-pool-updates#task#11.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, 9 fixtures, 131 steps, 72 passed, 59 mismatched, score 55.0%, 22 divergence clusters. All three steps below matched on status; the diffs are body members, and the expected side of each timestamp member is shape-asserted only ('<shaped-not-asserted>') — the recorded VALUE is not the requirement, the serialized form is.

Cause 1 — credentialbroker-control-pool-rename-and-tag-lifecycle#task#3, UpdateCredentialProviderPool, expected 202 / actual 202 (divergence_key service=credentialbroker-control|UpdateCredentialProviderPool|status=202->202|keys=$.createdAt,$.encryptionConfiguration,$.updatedAt):
  $.encryptionConfiguration: missing (expected {'serviceManaged': {}}, got None)
  $.createdAt: value_mismatch (expected '<shaped-not-asserted>', got a fractional epoch, e.g. 1797900805.7612505)
  $.updatedAt: value_mismatch (expected '<shaped-not-asserted>', got a fractional epoch, e.g. 1797900808.7907023)
  recurs at credentialbroker-control-provider-names-type-and-pool-updates#task#6 (affected_count 2)

Cause 2 — credentialbroker-control-credential-provider-pool-lifecycle#task#4, ListCredentialProviderPools, 200/200 (keys=$.items[0].createdAt,$.items[0].updatedAt):
  $.items[0].createdAt / $.items[0].updatedAt: value_mismatch (expected '<shaped-not-asserted>', got fractional epochs, e.g. 1797900837.5791256 / 1797900840.5791256)
  recurs at credentialbroker-control-pool-name-length-and-charset-bounds#task#5, credentialbroker-control-pool-tag-and-page-size-limits#task#13, credentialbroker-control-pool-tag-lifecycle#task#3, credentialbroker-control-provider-names-type-and-pool-updates#task#5 (affected_count 5)

Cause 3 — credentialbroker-control-provider-names-type-and-pool-updates#task#11, UpdateCredentialProvider, 202/202 (keys=$.createdAt,$.updatedAt):
  $.createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1797900774.7483573)
  $.updatedAt: value_mismatch (expected '<shaped-not-asserted>', got 1797900784.8295321)

## Steps to Reproduce
1. Cause 1 — replay fixture credentialbroker-control-pool-rename-and-tag-lifecycle, step task#3: create a pool with no encryptionConfiguration, wait for READY, then POST /UpdateCredentialProviderPool renaming it. The 202 body must report encryptionConfiguration = {"serviceManaged": {}} and must report createdAt/updatedAt as epoch-seconds values without a sub-second tail. Re-replay credentialbroker-control-provider-names-type-and-pool-updates#task#6 for the second member of the cluster.
2. Cause 2 — replay credentialbroker-control-credential-provider-pool-lifecycle, step task#4: POST /ListCredentialProviderPools after creating a pool and inspect items[0].createdAt / items[0].updatedAt; both must carry the same timestamp form as the get path, with no sub-second tail.
3. Cause 3 — replay credentialbroker-control-provider-names-type-and-pool-updates, step task#11: POST /UpdateCredentialProvider on a READY API_KEY provider and inspect createdAt/updatedAt in the 202 body; both must be epoch-seconds values without a sub-second tail.
4. Confirm the whole bundle by re-replaying simparity-wire-aws-v1 and checking that the three divergence keys above are gone.
