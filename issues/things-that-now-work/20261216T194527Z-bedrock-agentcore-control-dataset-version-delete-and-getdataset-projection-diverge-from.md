Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-dataset-delete-identifier-pattern-edges
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-dataset-delete-identifier-pattern-edges bedrock-agentcore-control-dataset-create-schema-type-enum-edge
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|DeleteDataset|4xx->2xx|$.message
Issue-Key: bedrock-agentcore-control|DeleteDataset|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|DeleteDataset|4xx->2xx|status
Issue-Key: bedrock-agentcore-control|DeleteDataset|2xx->2xx|$.status
Issue-Key: bedrock-agentcore-control|GetDataset|2xx->2xx|$.exampleCount
Issue-Key: bedrock-agentcore-control|GetDataset|2xx->2xx|$.exampleCountByField.turns
Issue-Key: bedrock-agentcore-control|GetDataset|2xx->2xx|$.schemaType
Issue-Related: 20261209T100707Z-bedrock-agentcore-control-response-bodies-omit-modeled-members-and-mis-shape.md
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# Dataset version delete and GetDataset projection diverge from AWS

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteDataset

## Description
The dataset version-scoped delete path accepts a malformed datasetVersion, reports the wrong lifecycle status for a version delete, and leaves GetDataset projecting the wrong example counts and an extra member. 4 causes in the dataset handlers/state. (Distinct from the open issue "Response bodies omit modeled members and mis-shape the API key secret ARN", which owns the plain downloadUrl/downloadUrlExpiresAt omission; the omission is re-noted here only as context for causes 3-4.)

Cause 1 of 4 - DeleteDataset accepts an invalid datasetVersion instead of rejecting it.
AWS: Smithy: DeleteDataset.datasetVersion is an httpQuery member with @pattern ^(DRAFT|[0-9]+)$; the operation declares ValidationException @httpError 400. Recorded response for a non-integer, non-DRAFT datasetVersion: HTTP 400 with $.message "datasetVersion must be a valid integer for version-specific delete" - the whole sentence is fixed text.
Emulator: HTTP 202 with the normal delete body and NO error member at all - it performs a delete for a version identifier the service must refuse.
Why: a client that mistypes a version silently destroys, or believes it destroyed, something; the modelled refusal never arrives and nothing distinguishes a valid from an invalid version request.
Fix: DeleteDataset input validation - enforce the datasetVersion pattern before the handler mutates state.
Traces: bedrock-agentcore-control-dataset-delete-identifier-pattern-edges#task#7.

Cause 2 of 4 - DeleteDataset reports DELETING for a version-scoped delete where AWS reports UPDATING.
AWS: Smithy: DeleteDataset output.status is required and targets the DatasetStatus enum; http code 202. Recorded response for deleting ONE version of a multi-version dataset: 202 with $.status "UPDATING" - the dataset itself survives, so the dataset-level status reflects a modification in progress, not a deletion.
Emulator: 202 with $.status "DELETING", i.e. it treats a version delete as a delete of the whole dataset.
Why: a client/waiter polling dataset status after dropping one version concludes the dataset is going away and stops using it, or waits for a DELETED that never comes.
Fix: the DeleteDataset handler's status derivation - distinguish version-scoped deletes (dataset remains, status UPDATING) from dataset-scoped deletes.
Traces: bedrock-agentcore-control-dataset-delete-identifier-pattern-edges#task#9.

Cause 3 of 4 - GetDataset reports zero examples after a version delete.
AWS: Smithy: GetDataset output.exampleCount is required (Long) and exampleCountByField is ExampleCountByField. Recorded response after the version delete above: $.exampleCount 1 and $.exampleCountByField.turns 1 - the counts describe the examples of the dataset version actually being read, which survive the deletion of a different version. (The same step also shows downloadUrl/downloadUrlExpiresAt absent; those two members are owned by the open "Response bodies omit modeled members" issue.)
Emulator: $.exampleCount 0 and $.exampleCountByField.turns 0.
Why: a client sees an empty dataset and skips evaluation runs over data that is present.
Fix: GetDataset's projection of example counts from dataset state - count the examples of the resolved version rather than of the mutated/removed one.
Traces: bedrock-agentcore-control-dataset-delete-identifier-pattern-edges#task#11.

Cause 4 of 4 - GetDataset emits schemaType where AWS omits it.
AWS: Smithy: GetDataset output.schemaType targets DatasetSchemaType and is OPTIONAL. The recorded GetDataset response for a dataset created with schemaType AGENTCORE_EVALUATION_SIMULATED_V1 carries NO schemaType member (together with no downloadUrl/downloadUrlExpiresAt). Hypothesis: AWS only surfaces schemaType for published versions, not for the draft read back here.
Emulator: includes "schemaType": "AGENTCORE_EVALUATION_SIMULATED_V1" in the body.
Why: a client branching on member presence (schema already assigned vs not) takes the wrong branch, and strict response comparisons fail.
Fix: the GetDataset serializer/projection - only emit schemaType in the cases AWS does.
Traces: bedrock-agentcore-control-dataset-create-schema-type-enum-edge#task#3.

## Evidence
Cause 1 - DeleteDataset, bedrock-agentcore-control-dataset-delete-identifier-pattern-edges#task#7: status expected 400, got 202; $.message expected "datasetVersion must be a valid integer for version-specific delete", got None; $headers.x-amzn-errortype expected a shaped error type, got None.
Cause 2 - DeleteDataset, bedrock-agentcore-control-dataset-delete-identifier-pattern-edges#task#9: both 202; $.status expected 'UPDATING', got 'DELETING'.
Cause 3 - GetDataset, bedrock-agentcore-control-dataset-delete-identifier-pattern-edges#task#11: both 200; $.exampleCount expected 1, got 0; $.exampleCountByField.turns expected 1, got 0 (plus $.downloadUrl / $.downloadUrlExpiresAt missing, owned elsewhere).
Cause 4 - GetDataset, bedrock-agentcore-control-dataset-create-schema-type-enum-edge#task#3: both 200; $.schemaType unexpected_present (expected absent, got 'AGENTCORE_EVALUATION_SIMULATED_V1').

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: DELETE /datasets/{datasetId}?datasetVersion=<non-integer, non-DRAFT> -> emulator answers 202 instead of 400 ValidationException.
3. Cause 2: create a dataset, publish a version, then delete ONE version -> response $.status is DELETING instead of UPDATING.
4. Cause 3: GET /datasets/{datasetId} after that version delete -> exampleCount/exampleCountByField come back 0 instead of the surviving version's counts.
5. Cause 4: create a dataset with schemaType AGENTCORE_EVALUATION_SIMULATED_V1 and GET it -> the response carries schemaType, which the recording omits.
