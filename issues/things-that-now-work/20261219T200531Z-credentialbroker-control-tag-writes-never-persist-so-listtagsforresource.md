Issue-Source: trace-sweep-divergence
Issue-Trace: credentialbroker-control-pool-rename-and-tag-lifecycle
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: credentialbroker-control-pool-rename-and-tag-lifecycle credentialbroker-control-pool-tag-lifecycle credentialbroker-control-pool-tag-and-page-size-limits credentialbroker-control-pool-untag-key-length-bound
Issue-Shape-Id: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.owner
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.stage
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-01
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-02
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-03
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-04
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-05
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-06
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-07
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-08
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-09
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-10
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-11
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-12
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-13
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-14
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-15
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-16
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-17
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-18
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-19
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-20
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-21
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-22
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-23
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-24
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-25
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-26
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-27
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-28
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-29
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-30
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-31
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-32
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-33
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-34
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-35
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-36
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-37
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-38
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-39
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-40
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-41
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-42
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-43
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-44
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-45
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-46
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-47
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-48
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-49
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.limit-key-50
Issue-Key: credentialbroker-control|ListTagsForResource|2xx->2xx|$.tags.kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk
Issue-Finder-Service: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Trace-Services: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Commit: 2bfd4de01f7541eee62a619491ca536a8682511b

# credentialbroker-control: tag writes never persist, so ListTagsForResource reports only create-time tags

> _Note: this issue was identified against the code base at commit `2bfd4de01f7541eee62a619491ca536a8682511b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
ONE root cause, observed as FOUR divergence clusters in the wire corpus (all four are listed under Traces and all four must be re-replayed before this issue is closed). A fixer that fixes tag persistence closes all four at once; a fixer that only makes one cluster pass has not closed this issue.

Cause 1 of 1: a successful TagResource call changes nothing that any later read can see, so every ListTagsForResource projection of a credential provider pool (and of a credential provider) reports only the tag map the resource was CREATED with. Added keys are absent and overwritten keys still carry their create-time value.

AWS: Smithy model com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane, operation TagResource (POST /TagResource, success 200, @idempotent, input resourceArn: ResourceArn @required @length 1..1010 @pattern ^arn:(aws|aws-cn|aws-us-gov|aws-iso|aws-iso-b):credentialbroker:[a-z0-9-]*:[0-9]{12}:credentialproviderpool/[a-z0-9]+((/credentialprovider/[a-z0-9]+)?)$, tags: TagMap @required @length 1..50). Its modeled documentation states the contract exactly: "Adds or replaces tags on a credential provider pool or a credential provider. A key that is already present on the resource has its value overwritten; keys that are not named are left alone. Takes effect immediately. The operation is idempotent." ListTagsForResource is @readonly (POST /ListTagsForResource, 200) and returns tags: TagMap @required @length 0..50 — the resource's CURRENT tag set, i.e. create-time tags with every subsequent TagResource add/overwrite applied and every UntagResource removal applied. "Takes effect immediately" means the very next ListTagsForResource must already reflect the write; there is no modeled eventual-consistency window. Tag keys and values are opaque: a key at the maximum modeled key length is tagged and read back like any other, and a 50-entry map is accepted whole (the only cap is TagMap @length max 50).

Emulator: ListTagsForResource answers 200 with a tag map that is missing every key TagResource was asked to add and still carries the pre-TagResource value for every key TagResource was asked to overwrite. Concretely, on the recorded pool lifecycles: after a TagResource adding an owner key and overwriting an existing stage key, the read answers with the owner key ABSENT and stage still at its create-time value (replay: "$.tags.owner: missing (expected 'platform', got None)", "$.tags.stage: value_mismatch (expected 'beta', got 'alpha')"); after a TagResource putting a full 50-entry map on the pool, the read answers with ALL fifty of those keys missing; after a TagResource adding a maximum-length tag key, the read answers with that key missing. UntagResource removals, by contrast, ARE reflected, which is why the surviving map is exactly the create-time map minus the untagged keys.

Root cause in this checkout: services/service-com-amazonaws-credentialbrokercontrol-awstesseracontrolplane/src/ops/tag_resource.rs is still an unmodified scaffold — its handle() body ends in Err(crate::scaffolded::Scaffolded::not_implemented("TagResource")) and the file still carries the '//! SCAFFOLDED, NOT IMPLEMENTED:' marker — so no TagResource request ever reaches the store. ListTagsForResource itself is implemented correctly: it locks the state, settles the clock and projects store.resource_tags(&input.resource_arn), so it faithfully reports whatever the store holds. The defect is entirely on the write side.

Related already-open issues, which do NOT cover these steps: 'Implement credentialbroker-control TagResource: unimplemented scaffold stub' (20261217T110308Z-credentialbroker-control-tagresource-stub.md) is grounded only in two BEHAVIORAL check ids and carries no wire replay key, so none of the four fixture steps below is bound to it and none would be re-replayed on its fix; '20261217T142433Z-credentialbroker-control-pool-and-provider-projections-omit-encryptionconfiguration.md' covers the EMPTY tags map emitted on create responses, not the loss of post-create tag writes; '20261219T171417Z-credentialbroker-control-2-net-new-causes-a-pool.md' covers pool-delete conflict and resourceArn handling. This issue is the one that binds the tag-persistence defect to the fixture steps that prove it.

Why: a client that tags a pool or provider after creation — to categorize it or to gate access with tag-based IAM policies, which is the use the model's TagMap documentation names — reads its own write back and sees it was silently discarded, with a 200 on the write. Tag-driven inventory, cost allocation and tag-condition authorization all operate on a tag set that is permanently frozen at creation. Overwrite is worse than loss: the read answers the STALE value, so a client cannot even detect that the update was dropped by checking for absence, and a policy keyed on the new value keeps matching the old one.

Fix: implement the TagResource handler in services/service-com-amazonaws-credentialbrokercontrol-awstesseracontrolplane/src/ops/tag_resource.rs against the shared tag store the implemented ListTagsForResource and UntagResource already read and write (crate::state::service_state / store.resource_tags), applying merge-and-overwrite semantics — named keys replace their value, unnamed keys are left alone — for both pool ARNs and provider ARNs, refusing an unknown resource with ResourceNotFoundException (404) and an ARN no resource could carry with ValidationException (400) exactly as the sibling tag operations do, and answering 200 with the empty TagResourceResponse. Delete the file's '//! SCAFFOLDED, NOT IMPLEMENTED:' marker line only once the handler is real. No change is needed in ListTagsForResource's handler or serializer.

Traces (the four clusters of this one cause):
  Cluster 1 (representative, Issue-Trace/Issue-Step above): credentialbroker-control-pool-rename-and-tag-lifecycle#task#8 — added key absent and overwritten key stale; also credentialbroker-control-pool-tag-lifecycle#task#6, credentialbroker-control-pool-tag-lifecycle#task#8.
  Cluster 2: credentialbroker-control-pool-rename-and-tag-lifecycle#task#10 — overwritten key still at its create-time value after the untag; also credentialbroker-control-pool-rename-and-tag-lifecycle#task#12, credentialbroker-control-pool-tag-lifecycle#task#10.
  Cluster 3: credentialbroker-control-pool-tag-and-page-size-limits#task#7 — all fifty tagged keys missing; also credentialbroker-control-pool-tag-and-page-size-limits#task#10.
  Cluster 4: credentialbroker-control-pool-untag-key-length-bound#task#5 — the maximum-length tag key that must survive the untag is missing.

## Evidence
Fixture credentialbroker-control-pool-rename-and-tag-lifecycle, step task#8 (ListTagsForResource on the pool, after a TagResource that adds owner and overwrites stage):
  expected HTTP 200, body tags containing owner='platform' and stage='beta'
  actual   HTTP 200, replay detail: "$.tags.owner: missing (expected 'platform', got None)" and "$.tags.stage: value_mismatch (expected 'beta', got 'alpha')"
  ('alpha' is the value the pool was CREATED with; 'platform'/'beta' are the values the preceding TagResource call sent. The key names and values are this recording's request data, not part of the requirement — the requirement is that the read reflects whatever keys/values the preceding TagResource sent.)

Fixture credentialbroker-control-pool-rename-and-tag-lifecycle, step task#10 (same read after an UntagResource removed the added key):
  expected the overwritten key at its new value; actual "$.tags.stage: value_mismatch (expected 'beta', got 'alpha')" — the untag removal IS reflected, the tag overwrite is not.

Fixture credentialbroker-control-pool-tag-and-page-size-limits, step task#7 (ListTagsForResource after a TagResource putting a full 50-entry map, the TagMap @length max):
  expected HTTP 200 with all fifty keys present; actual HTTP 200 with every one of the fifty reported "missing (expected '<value>', got None)".

Fixture credentialbroker-control-pool-untag-key-length-bound, step task#5 (ListTagsForResource after tagging a maximum-length tag key and untagging a different one):
  expected HTTP 200 with that long key present with its value; actual HTTP 200 with it "missing (expected 'kept', got None)".

Source evidence: services/service-com-amazonaws-credentialbrokercontrol-awstesseracontrolplane/src/ops/tag_resource.rs line 4 still carries '//! SCAFFOLDED, NOT IMPLEMENTED:' and line 174 is Err(crate::scaffolded::Scaffolded::not_implemented("TagResource")) — the write never reaches the store. src/ops/list_tags_for_resource.rs lines 141-159 lock the store, settle the clock and project store.resource_tags(..) faithfully, so the read side is correct.

Status/code/message note: no status or error-code divergence is claimed here — both expected and actual are HTTP 200 on the read. The divergence is the response BODY's tags map.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1) against it.
2. Against credentialbroker-control, call CreateCredentialProviderPool with a tag map (e.g. one key at some value).
3. Call TagResource on the returned pool ARN with a map that both ADDS a new key and OVERWRITES the existing key with a different value.
4. Call ListTagsForResource on the same pool ARN. Observe HTTP 200 whose tags map omits the added key entirely and still carries the create-time value for the overwritten key — the TagResource write is not reflected.
5. Repeat step 3 with a full 50-entry map (TagMap @length max) and with a maximum-length tag key: ListTagsForResource reports none of those keys.
6. Call UntagResource for one of the create-time keys and read again: the REMOVAL is reflected, confirming the read path and the untag path work and only the tag write is lost.
7. Replay the bound steps directly: credentialbroker-control-pool-rename-and-tag-lifecycle#task#8 and #task#10, credentialbroker-control-pool-tag-and-page-size-limits#task#7, credentialbroker-control-pool-untag-key-length-bound#task#5.
