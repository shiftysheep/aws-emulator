Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-threat-model-batch-delete
Issue-Step: task#15
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-threat-model-batch-delete securityagent-threat-model-job-lifecycle securityagent-threat-model-job-tasks securityagent-threat-model-lifecycle
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.notFound[*]
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*]
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].logConfig.logGroup
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].threatModelId
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].title
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].description
Issue-Related: 20261215T091425Z-securityagent-threat-model-responses-omit-ownerid-agentinstanceid-scopedocs.md
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: bd6c859f6de994bb9d4ce07e8aa8b29a1d432cba

# securityagent BatchGetThreatModels returns unknown threat-model ids as found instead of notFound

> _Note: this issue was identified against the code base at commit `bd6c859f6de994bb9d4ce07e8aa8b29a1d432cba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetThreatModels

## Description
BatchGetThreatModels does not partition the requested ids into found/not-found against live state: it answers from a store that still holds models the service no longer has, so ids that AWS reports under `notFound` come back as full entries in `threatModels`, and the content it serves for an id can be a different model's state.

Cause 1 of 3: a deleted threat-model id is returned in `threatModels` instead of in `notFound`.
AWS: BatchGetThreatModels (Smithy: services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json; input threatModelIds @required -> ThreatModelIdList, agentSpaceId @required; output `threatModels` -> ThreatModelList "The list of threat models that were found" and `notFound` -> ThreatModelIdList "The list of threat model identifiers that were not found"). The operation is partial-success by design: it answers HTTP 200 and places every requested id that does not resolve to a live threat model into `notFound`, returning no entry for it in `threatModels`. Recorded behavior confirms that after the model is deleted, the same id is answered with `threatModels: []` and `notFound: [<that id>]`.
Emulator: status 200, but `$.threatModels[0]` is an EXTRA full threat-model entry for the deleted id (replay: `extra (expected None, got {...})`) and `$.notFound[0]` is missing (expected the deleted id, got None) — the deletion left the read path's view of the model intact.
Why: a client that uses BatchGetThreatModels to confirm a delete, or to reconcile a list of ids against what still exists, is told a deleted model is alive. Any logic driven by `notFound` (retry, cleanup verification, cache invalidation) never fires, and callers act on state AWS has removed.
Fix: the BatchGetThreatModels handler's lookup and its found/not-found partition, together with the delete path that must remove the model from the store the handler reads (services/service-com-amazonaws-securityagent-securityagent/src/ops/, batch_get_threat_models plus the threat-model state in src/state.rs). Note BatchDeleteThreatModels is itself an unimplemented scaffold stub with its own open issue (20261214T233712Z-securityagent-batchdeletethreatmodels-stub.md); that issue covers the delete operation's absence, NOT this read-path partition, which also mis-answers ids that were never created.
Traces: securityagent-threat-model-batch-delete#task#15 (also securityagent-threat-model-job-lifecycle#task#17, securityagent-threat-model-job-tasks#task#14, securityagent-threat-model-lifecycle#task#13).

Cause 2 of 3: a mixed batch of one live and one absent id returns two found entries and an empty notFound, and the entry at the requested position is the wrong model.
AWS: as Cause 1 — for a batch naming one live id and one id that does not resolve, the 200 body carries exactly one entry in `threatModels` (the live model, with its own threatModelId, title and logConfig.logGroup) and the other id in `notFound`.
Emulator: `$.threatModels[0].threatModelId` and `$.threatModels[0].title` are a different model's values than the one AWS returns, `$.threatModels[0].logConfig.logGroup` likewise names the other model's id in its `/aws/securityagent/<agentSpaceName>/<threatModelId>` path, `$.threatModels[1]` is an extra entry, and `$.notFound[0]` is missing. The handler returns every model it knows of for the agent space rather than resolving the requested ids.
Why: a client indexing `threatModels` to match the ids it asked for reads another model's title, log group and scope — it silently attributes one model's configuration to another id.
Fix: as Cause 1 — the handler must resolve each requested id individually and preserve the correspondence between the request's ids and the answer.
Traces: securityagent-threat-model-batch-delete#task#10.

Cause 3 of 3: BatchGetThreatModels serves pre-update values after a threat model is updated.
AWS: recorded behavior — after the model's title and description are changed, the next BatchGetThreatModels read returns the NEW title and description for that id.
Emulator: `$.threatModels[0].title` and `$.threatModels[0].description` are still the values the model was created with (replay: expected the updated title/description, got the original ones).
Why: a client that updates a model and then reads it back sees its change vanish, and any config-drift or idempotency check built on that read loops or reports a false mismatch.
Fix: the threat-model state's update path and the read the BatchGetThreatModels handler performs against it. This is likely downstream of UpdateThreatModel being an unimplemented scaffold stub (open issue 20261214T233712Z-securityagent-updatethreatmodel-stub.md); that issue covers the write operation, this step records the read-back the corpus asserts, so re-replay this step after that stub lands.
Traces: securityagent-threat-model-job-lifecycle#task#10.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. All three clusters answer HTTP 200 where AWS also answers 200; the divergence is in which ids land in `threatModels` vs `notFound` and what state those entries carry.

Cause 1 — securityagent-threat-model-batch-delete#task#15, BatchGetThreatModels (cluster of 4 steps):
  $.threatModels[0]: extra (expected None, got a full threat-model entry for the deleted id, including its agentSpaceId, title, scopeDocs, serviceRole, logConfig.logGroup, createdAt/updatedAt)
  $.notFound[0]: missing (expected the deleted threat-model id, got None)
  Cluster also covers securityagent-threat-model-job-lifecycle#task#17, securityagent-threat-model-job-tasks#task#14, securityagent-threat-model-lifecycle#task#13.

Cause 2 — securityagent-threat-model-batch-delete#task#10, BatchGetThreatModels:
  $.threatModels[0].threatModelId: value_mismatch (the requested live id was expected; a different model's id was returned)
  $.threatModels[0].title: value_mismatch (expected the live model's title, got the other model's title)
  $.threatModels[0].logConfig.logGroup: value_mismatch (same /aws/securityagent/<space>/<threatModelId> path, but built from the other model's id)
  $.threatModels[1]: extra (expected None, got the model AWS returned at index 0)
  $.notFound[0]: missing

Cause 3 — securityagent-threat-model-job-lifecycle#task#10, BatchGetThreatModels:
  $.threatModels[0].title: value_mismatch (expected the post-update title, got the pre-update title)
  $.threatModels[0].description: value_mismatch (expected the post-update description, got the pre-update description)

The concrete ids, titles and bucket names in the replay output are that run's fill-ins; the requirement is the partition (unresolvable ids -> notFound, resolvable ids -> threatModels, one entry per resolved id) and that the entry served for an id is that id's own current state. Smithy: BatchGetThreatModelsOutput.threatModels/notFound with those exact docs; no per-operation errors are modelled, which is why absence is reported in-band at 200 rather than as an exception.

## Steps to Reproduce
1. Boot the emulator and point a securityagent client at it.
2. Create an agent space and two threat models A and B in it.
3. Call securityagent.batch_get_threat_models(agentSpaceId=..., threatModelIds=[A]) — observe that B is also returned in `threatModels` and `notFound` is empty (Cause 2 pattern: ask for one id, get every model in the space, in store order).
4. Ask for an id that was never created: securityagent.batch_get_threat_models(agentSpaceId=..., threatModelIds=["tm-00000000-0000-0000-0000-000000000000"]) — AWS returns threatModels=[] and notFound=[that id].
5. Delete a threat model, then batch_get it again — the emulator still returns it under `threatModels` and leaves `notFound` empty instead of returning notFound=[deleted id] (Cause 1).
6. Update a threat model's title and description, then batch_get it — the emulator serves the pre-update title/description (Cause 3).
7. Re-replay securityagent-threat-model-batch-delete#task#15, securityagent-threat-model-batch-delete#task#10 and securityagent-threat-model-job-lifecycle#task#10 to confirm all three causes are closed.
