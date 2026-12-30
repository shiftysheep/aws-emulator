Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__bedrock-agentcore-control__logs.dataset-generation-custom-identifier-named-as-managed-identifier-rejected bedrock-agentcore__bedrock-agentcore-control__logs.dataset-generation-redaction-masks-custom-identifier-matches-in-examples
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__logs.dataset-generation-custom-identifier-named-as-managed-identifier-rejected|run#25|AssertionError|raise AssertionError(f"a custom identifier named {_MANAGED_NAME!r} was accepted: {accepted!r}")
Issue-Key: bedrock-agentcore__bedrock-agentcore-control__logs.dataset-generation-redaction-masks-custom-identifier-matches-in-examples|run#29|AssertionError|assert summary is not None and summary.get("scenariosScanned") == 1, (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# bedrock-agentcore: StartDatasetGeneration accepts a custom data identifier that reuses a managed identifier's name, and a completed redacting generation reports no redactionSummary

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDatasetGeneration

## Description
Two net-new root causes in the Bedrock AgentCore dataset-generation redaction path.

Cause 1 of 2: a custom data identifier named after a managed identifier is accepted.
AWS: StartDatasetGeneration refuses a redaction configuration whose customDataIdentifiers entry reuses a managed identifier's name (e.g. EMAIL_ADDRESS) with ValidationException, HTTP 400, and the message `customDataIdentifiers['<name>'].name must not match a managed identifier` — the fixed text is `customDataIdentifiers['`, `'].name must not match a managed identifier`, and the quoted name is the one taken from the request — and starts nothing, so ListDatasetGenerations for the dataset stays empty. Recorded behavior for the message; the operation models ValidationException as a client error.
Emulator: answers HTTP 202 with a started generation — {'generationId': '<name>-9f8d200001', 'name': '<name>', 'datasetId': '<id>', 'status': 'IN_PROGRESS', 'createdAt': ...} — so the refused request leaves a generation under the dataset.
Why: a caller that relies on the name-collision guard silently gets a generation whose custom rule shadows a managed identifier, and the dataset then carries a generation AWS would never have created.
Fix: the redactionConfiguration validation in the StartDatasetGeneration handler.
Traces: bedrock-agentcore__bedrock-agentcore-control__logs.dataset-generation-custom-identifier-named-as-managed-identifier-rejected.

Cause 2 of 2: a completed redacting generation reports no redactionSummary.
AWS: GetDatasetGeneration of a COMPLETED generation whose redaction configuration carries a custom identifier reports a redactionSummary holding scenariosScanned (the number of scenarios scanned — one per scanned session) and findingCounts keyed by the custom identifier's name, and the generation's examples have each matched value replaced by '*' repeated for the value's length.
Emulator: redactionSummary is absent from the COMPLETED generation (reported as None), so neither scenariosScanned nor findingCounts is ever observable.
Why: a client cannot tell whether redaction ran or what it matched; a pipeline gated on findingCounts reads the generation as having scanned nothing.
Fix: the redaction summary produced by the dataset-generation worker and serialized by GetDatasetGeneration.
Traces: bedrock-agentcore__bedrock-agentcore-control__logs.dataset-generation-redaction-masks-custom-identifier-matches-in-examples.

## Evidence
Cause 1: "a custom identifier named 'EMAIL_ADDRESS' was accepted: {'ResponseMetadata': {'HTTPStatusCode': 202, ...}, 'generationId': 'sim2real-xsvc-badrule-775d11b8110f-9f8d200001', 'name': 'sim2real-xsvc-badrule-775d11b8110f', 'datasetId': 'sim2real_xsvc_rulename_44539eb1bf69-t0uo62ygx8', 'status': 'IN_PROGRESS', 'createdAt': datetime.datetime(2026, 12, 29, 16, 37, 28, 914000, tzinfo=tzlocal())}" — expected ('ValidationException', "customDataIdentifiers['EMAIL_ADDRESS'].name must not match a managed identifier").
Cause 2: "the redacting generation reported redactionSummary None, expected one scanned scenario".

## Steps to Reproduce
1. Create a dataset with bedrock-agentcore-control:CreateDataset and wait for ACTIVE; write traced sessions to a CloudWatch Logs group it reads.
2. Call bedrock-agentcore:StartDatasetGeneration with a redaction configuration whose customDataIdentifiers entry is named EMAIL_ADDRESS — it answers 202 with a generationId instead of 400 ValidationException, and ListDatasetGenerations then lists it.
3. Call StartDatasetGeneration with a free-named custom identifier (e.g. case_ref with regex CS-[0-9]{5}), wait for COMPLETED, and read GetDatasetGeneration — redactionSummary is absent, so scenariosScanned and findingCounts cannot be read.
