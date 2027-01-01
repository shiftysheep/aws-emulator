Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-data-automation-library-name-length-bound
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-data-automation-library-name-length-bound bedrock-data-automation-project-audio-pii-entity-type-enum
Issue-Shape-Id: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Key: bedrock-data-automation|GetDataAutomationLibrary|2xx->2xx|$.library.entityTypes[*].entityMetadata
Issue-Key: bedrock-data-automation|GetDataAutomationProject|2xx->2xx|$.project.overrideConfiguration.audio.modalityProcessing
Issue-Key: bedrock-data-automation|GetDataAutomationProject|2xx->2xx|$.project.overrideConfiguration.audio.sensitiveDataConfiguration.piiEntitiesConfiguration.redactionMaskMode
Issue-Finder-Service: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Trace-Services: com.amazonaws.bedrockdataautomation#AmazonBedrockKeystoneBuildTimeService
Issue-Commit: c4ec7fcaa46f129d363f8b7edf38c6f587d078f2

# Project and library reads retype or drop configuration fields

> _Note: this issue was identified against the code base at commit `c4ec7fcaa46f129d363f8b7edf38c6f587d078f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDataAutomationLibrary

## Description
This issue bundles TWO causes in which a successful (200) read returns a body that does not match the modelled response: one member is serialized with the wrong JSON type, and two members written at create time are missing from the read. A fixer must close both before submitting.

Cause 1 of 2 - GetDataAutomationLibrary serializes entityMetadata as an object instead of a string (fixture bedrock-data-automation-library-name-length-bound, step task#2).
AWS: Smithy: GetDataAutomationLibrary.output.library -> DataAutomationLibrary.entityTypes -> EntityTypeInfoList of EntityTypeInfo{entityType, entityMetadata}; EntityMetadata is a STRING shape, documented as "JSON string representing relevant metadata for the entity type". AWS therefore emits entityMetadata as a JSON string whose contents are the encoded metadata document.
Emulator: emits entityMetadata as a nested JSON object ({"ingestionJobCount":0} in the replay) rather than a string, so the member's wire type is wrong.
Why: a generated SDK deserializing EntityTypeInfo expects a string at this member and fails to parse the response or errors on the type; a client that does json.loads on the member's value cannot, because it is already an object. The emulator serves a body no AWS client can round-trip.
Fix: the GetDataAutomationLibrary response serializer (and whatever builds EntityTypeInfo for library reads) - render entityMetadata as a JSON-encoded string.
Traces: bedrock-data-automation-library-name-length-bound#task#2.

Cause 2 of 2 - GetDataAutomationProject drops audio override configuration members supplied at create (fixture bedrock-data-automation-project-audio-pii-entity-type-enum, step task#4).
AWS: Smithy: CreateDataAutomationProject.overrideConfiguration -> OverrideConfiguration.audio -> AudioOverrideConfiguration{modalityProcessing: ModalityProcessingConfiguration{state}, languageConfiguration, sensitiveDataConfiguration}, and SensitiveDataConfiguration.piiEntitiesConfiguration -> PIIEntitiesConfiguration{piiEntityTypes, redactionMaskMode: PIIRedactionMaskMode enum}. GetDataAutomationProject returns the project with the overrideConfiguration it was created with, so every member accepted on create reappears on read.
Emulator: GetDataAutomationProject returns the project with overrideConfiguration.audio.modalityProcessing absent entirely and overrideConfiguration.audio.sensitiveDataConfiguration.piiEntitiesConfiguration.redactionMaskMode absent, although the create call carried them.
Why: the two members are silently lost - a client reading its project back sees modality processing and the PII redaction mask mode unset, so a round-trip read-modify-update rewrites the project without them, changing the project's behavior; and configuration-drift checks comparing the submitted and returned project always report a difference.
Fix: the project state record and the GetDataAutomationProject response serializer - persist and re-emit the full AudioOverrideConfiguration, including modalityProcessing and PIIEntitiesConfiguration.redactionMaskMode.
Traces: bedrock-data-automation-project-audio-pii-entity-type-enum#task#4.

No open bedrock-data-automation issue covers either cause.

## Evidence
Cause 1 - GetDataAutomationLibrary, status 200 matched; $.library.entityTypes[0].entityMetadata: value_mismatch - the recording asserts the modelled shape (a string) and the emulator returned the object '{"ingestionJobCount":0}'. Smithy: EntityMetadata is type string.
Cause 2 - GetDataAutomationProject, status 200 matched; $.project.overrideConfiguration.audio.modalityProcessing: missing (expected {'state': 'ENABLED'}, got None); $.project.overrideConfiguration.audio.sensitiveDataConfiguration.piiEntitiesConfiguration.redactionMaskMode: missing (expected 'ENTITY_TYPE', got None). Both values were supplied by the preceding CreateDataAutomationProject step in the same fixture.

## Steps to Reproduce
Replay the wire corpus against the emulator:
1. Create a library and GetDataAutomationLibrary on it (fixture bedrock-data-automation-library-name-length-bound, step task#2) - inspect library.entityTypes[0].entityMetadata and observe a JSON object where the model declares a string.
2. CreateDataAutomationProject with overrideConfiguration.audio.modalityProcessing.state=ENABLED and overrideConfiguration.audio.sensitiveDataConfiguration.piiEntitiesConfiguration.redactionMaskMode=ENTITY_TYPE, then GetDataAutomationProject on the returned projectArn (fixture bedrock-data-automation-project-audio-pii-entity-type-enum, step task#4) - observe both members absent from the returned project.
