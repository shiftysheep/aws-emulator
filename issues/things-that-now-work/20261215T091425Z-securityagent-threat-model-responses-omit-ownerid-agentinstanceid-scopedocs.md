Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-threat-lifecycle
Issue-Step: setup#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-threat-lifecycle securityagent-threat-model-job-tasks securityagent-threat-model-lifecycle securityagent-threat-model-batch-delete securityagent-threat-model-job-lifecycle
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|CreateThreatModel|2xx->2xx|$.agentInstanceId
Issue-Key: securityagent|CreateThreatModel|2xx->2xx|$.assets.actors
Issue-Key: securityagent|CreateThreatModel|2xx->2xx|$.assets.allowedDomains
Issue-Key: securityagent|CreateThreatModel|2xx->2xx|$.assets.clientCertificates
Issue-Key: securityagent|CreateThreatModel|2xx->2xx|$.assets.documents
Issue-Key: securityagent|CreateThreatModel|2xx->2xx|$.assets.endpoints
Issue-Key: securityagent|CreateThreatModel|2xx->2xx|$.assets.excludePaths
Issue-Key: securityagent|CreateThreatModel|2xx->2xx|$.assets.integratedRepositories
Issue-Key: securityagent|CreateThreatModel|2xx->2xx|$.assets.sourceCode
Issue-Key: securityagent|CreateThreatModel|2xx->2xx|$.assets.trustedCaCertificates
Issue-Key: securityagent|CreateThreatModel|2xx->2xx|$.ownerId
Issue-Key: securityagent|CreateThreatModel|2xx->2xx|$.scopeDocs[*].location
Issue-Key: securityagent|CreateThreatModel|2xx->2xx|$.scopeDocs[*].purpose
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].agentInstanceId
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].assets.actors
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].assets.allowedDomains
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].assets.clientCertificates
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].assets.documents
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].assets.endpoints
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].assets.excludePaths
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].assets.integratedRepositories
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].assets.sourceCode
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].assets.trustedCaCertificates
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].ownerId
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].scopeDocs[*].purpose
Issue-Key: securityagent|BatchGetThreatModels|2xx->2xx|$.threatModels[*].scopeDocs[*].location
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: bd6c859f6de994bb9d4ce07e8aa8b29a1d432cba

# securityagent threat-model responses omit ownerId, agentInstanceId, scopeDocs detail and empty asset lists

> _Note: this issue was identified against the code base at commit `bd6c859f6de994bb9d4ce07e8aa8b29a1d432cba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateThreatModel

## Description
Every securityagent response that serialises a threat model (CreateThreatModel's output and the threatModels[] members of BatchGetThreatModels) is serialised from a record that drops the ownership/instance identity of the model, drops the per-document detail of scopeDocs, and emits the Assets structure as a bare `{}` instead of a structure whose seven list members are present and empty. All five causes below are the SAME serialisation/state defect seen through different operations, so they share one fix, but each must be closed and re-replayed on its own step.

Cause 1 of 5: CreateThreatModel output omits ownerId, agentInstanceId, scopeDocs[].purpose and scopeDocs[].location, and returns assets as an empty object.
AWS: CreateThreatModel (Smithy: services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json; CreateThreatModelOutput members threatModelId @required, title, agentSpaceId, description, assets -> Assets, scopeDocs -> DocumentList of DocumentInfo, serviceRole, logConfig, createdAt/updatedAt @timestampFormat date-time). The model does not declare ownerId, agentInstanceId, or the DocumentInfo members purpose and location, so for those four fields this is recorded behavior only: HTTP 200 responses in the corpus carry `ownerId` (the 12-digit account id that owns the agent space), `agentInstanceId` (the `as-<uuid>` instance the model is bound to), and, for each entry of scopeDocs, the `purpose` the request supplied and a `location` object `{bucket, key}` echoing where the scope document lives. Also recorded: the `assets` structure is always rendered with every member of Assets present — endpoints, actors, documents, sourceCode, integratedRepositories, trustedCaCertificates, clientCertificates — as an empty list when nothing was supplied, never as `{}`.
Emulator: status is 200 and the other members match, but `$.ownerId`, `$.agentInstanceId`, `$.assets.endpoints`, `$.assets.actors`, `$.assets.documents`, `$.assets.sourceCode`, `$.assets.integratedRepositories`, `$.assets.trustedCaCertificates`, `$.assets.clientCertificates`, `$.scopeDocs[0].purpose` and `$.scopeDocs[0].location` are all absent from the body (replay reports each as `missing (expected ..., got None)`).
Why: a client that reads `response['ownerId']` or `response['agentInstanceId']` to key the model to an account/instance gets a KeyError instead of a value, and a client that iterates `assets['sourceCode']` (or any other asset list) to decide what the model will analyse must special-case the absent key rather than iterating an empty list. Code that re-submits the scope documents it got back loses the bucket/key and purpose it sent in.
Fix: the threat-model response serializer and the state record it reads — the output builder in the CreateThreatModel handler (services/service-com-amazonaws-securityagent-securityagent/src/ops/create_threat_model.rs) plus the stored threat-model record that must retain ownerId, agentInstanceId and the full scope-document descriptor; the Assets serializer must default each of the seven lists to [].
Traces: securityagent-threat-lifecycle#setup#6 (also securityagent-threat-model-job-tasks#setup#7, securityagent-threat-model-lifecycle#task#7).

Cause 2 of 5: the same CreateThreatModel omission on a model created with scopeDocs but no location echo.
AWS: as Cause 1 — the 200 body carries ownerId, agentInstanceId, scopeDocs[].purpose and the seven empty asset lists.
Emulator: `$.ownerId`, `$.agentInstanceId`, `$.scopeDocs[0].purpose` and all seven `$.assets.*` lists missing.
Why / Fix: as Cause 1.
Traces: securityagent-threat-model-batch-delete#task#6 (also securityagent-threat-model-batch-delete#task#7).

Cause 3 of 5: BatchGetThreatModels renders each found model with the same fields missing.
AWS: BatchGetThreatModels (Smithy: BatchGetThreatModelsOutput.threatModels -> ThreatModelList of ThreatModel; ThreatModel members threatModelId/agentSpaceId/title/assets @required). Recorded behavior only for ownerId, agentInstanceId and the DocumentInfo purpose/location members: every `threatModels[]` entry carries them exactly as the creating call did, and `assets` is rendered with all seven lists present.
Emulator: `$.threatModels[0].ownerId`, `$.threatModels[0].agentInstanceId`, `$.threatModels[0].scopeDocs[0].purpose` and every `$.threatModels[0].assets.*` list missing, even though `assets` is @required on ThreatModel.
Why: a read-back of a model does not round-trip what the create returned, so a client cannot compare the two or use the batch read as its source of truth for ownership.
Fix: the ThreatModel serializer shared by the BatchGetThreatModels handler (same serializer as Cause 1).
Traces: securityagent-threat-model-batch-delete#task#13.

Cause 4 of 5: the same omission on a CreateThreatModel whose scopeDocs name an S3 location.
AWS: as Cause 1; the recorded 200 echoes `scopeDocs[0].location` as `{bucket: <the bucket from the request>, key: <the key from the request>}` — both values come from the request, the object shape is the requirement.
Emulator: `$.ownerId`, `$.agentInstanceId`, `$.scopeDocs[0].location` and all seven `$.assets.*` lists missing.
Why / Fix: as Cause 1.
Traces: securityagent-threat-model-job-lifecycle#task#7.

Cause 5 of 5: the same omission in a BatchGetThreatModels read of a model created with both purpose and location.
AWS: as Cause 3; `threatModels[0].scopeDocs[0]` carries both `purpose` and `location {bucket, key}`.
Emulator: `$.threatModels[0].ownerId`, `$.threatModels[0].agentInstanceId`, `$.threatModels[0].scopeDocs[0].purpose`, `$.threatModels[0].scopeDocs[0].location` and all seven `$.threatModels[0].assets.*` lists missing.
Why / Fix: as Cause 3.
Traces: securityagent-threat-model-lifecycle#task#10.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Five mismatch clusters, all status 200 -> 200, body-only divergence.

Cause 1 — securityagent-threat-lifecycle#setup#6, CreateThreatModel:
  $.ownerId: missing (expected the account id, got None)
  $.assets.endpoints / actors / documents / sourceCode / integratedRepositories / excludePaths / allowedDomains / trustedCaCertificates / clientCertificates: missing (expected [], got None)
  $.scopeDocs[0].purpose: missing (expected a purpose string, got None)
  $.scopeDocs[0].location: missing (expected {bucket, key}, got None)
  $.agentInstanceId: missing (expected an as-<uuid>, got None)
  Cluster also covers securityagent-threat-model-job-tasks#setup#7 and securityagent-threat-model-lifecycle#task#7.

Cause 2 — securityagent-threat-model-batch-delete#task#6, CreateThreatModel: same set minus location; cluster also covers task#7.

Cause 3 — securityagent-threat-model-batch-delete#task#13, BatchGetThreatModels: same set under $.threatModels[0].*.

Cause 4 — securityagent-threat-model-job-lifecycle#task#7, CreateThreatModel: same set, with $.scopeDocs[0].location expected as a {bucket, key} object.

Cause 5 — securityagent-threat-model-lifecycle#task#10, BatchGetThreatModels: same set under $.threatModels[0].*, including both scopeDocs[0].purpose and scopeDocs[0].location.

None of the diverging fields is a per-run value: the divergence is the ABSENCE of the key in every case (the ids and bucket names quoted by the replay output are that run's fill-ins, not the requirement). Smithy citation: CreateThreatModelOutput / ThreatModel / Assets / DocumentInfo in services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json — Assets declares seven list members and ThreatModel marks assets @required; ownerId, agentInstanceId, DocumentInfo.purpose and DocumentInfo.location are recorded behavior only.

## Steps to Reproduce
1. Boot the emulator and point a securityagent client at it.
2. iam.create_role(...) -> role_arn; securityagent.create_agent_space(name=..., awsResources={"s3Buckets": [<bucket>]}) -> agentSpaceId (note: CreateAgentSpace awsResources has its own open issue).
3. securityagent.create_threat_model(agentSpaceId=..., title=..., description=..., serviceRole=role_arn, scopeDocs=[{"s3Location"/"artifactId": ..., "purpose": ...}]).
4. Inspect the 200 body: `ownerId` and `agentInstanceId` are absent; `assets` is `{}` instead of a structure with endpoints/actors/documents/sourceCode/integratedRepositories/trustedCaCertificates/clientCertificates each `[]`; `scopeDocs[0]` carries neither `purpose` nor `location`.
5. securityagent.batch_get_threat_models(agentSpaceId=..., threatModelIds=[<threatModelId>]) and inspect `threatModels[0]`: the same fields are absent there too, even though `assets` is @required on ThreatModel.
6. Re-replay securityagent-threat-lifecycle#setup#6, securityagent-threat-model-batch-delete#task#6, securityagent-threat-model-batch-delete#task#13, securityagent-threat-model-job-lifecycle#task#7 and securityagent-threat-model-lifecycle#task#10 to confirm all five causes are closed.
