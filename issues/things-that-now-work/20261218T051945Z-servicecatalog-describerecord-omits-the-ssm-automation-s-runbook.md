Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-service-action-execute-on-provisioned-product
Issue-Step: task#17
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-service-action-execute-on-provisioned-product
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|DescribeRecord|2xx->2xx|$.RecordOutputs[*]
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 0fd31235404bb2997627684d0ce9754d2b271596

# servicecatalog: DescribeRecord omits the SSM automation's runbook outputs from a self-service action execution record

> _Note: this issue was identified against the code base at commit `0fd31235404bb2997627684d0ce9754d2b271596`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRecord

## Description
ONE net-new root cause in the emulated AWS Service Catalog service (sdkId servicecatalog), found by replaying the wire corpus simparity-wire-aws-v1 against the emulator built from this checkout. It must be closed before this issue is submitted.

Cause 1 of 1: the record of an EXECUTE_PROVISIONED_PRODUCT_SERVICE_ACTION never reports the outputs the Systems Manager automation the action ran produced, so DescribeRecord answers 200 with a RecordOutputs list that is missing one entry per document-level output the runbook declares.

AWS: Smithy (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): DescribeRecord takes Id (required, len 1..100, pattern ^[a-zA-Z0-9_\-]*$) with optional PageToken/PageSize (0..20) and answers RecordDetail + RecordOutputs (list of RecordOutput {OutputKey, OutputValue, Description}) + NextPageToken; the only modelled error is ResourceNotFoundException (HTTP 400). The model fixes neither the output keys nor their order, so what a record of a self-service action execution reports is recorded behavior only. The recording for this fixture shows that, once the execution has settled, the record's RecordOutputs carry — in addition to the resource the action was performed on, the ProvisionedProductActionId entry and the AutomationExecutionID entry — one entry per output the Automation runbook declares at document level, keyed by the `<step>.<output>` name the runbook declares it by and carrying the values that step produced, stated as a bracketed list of single-quoted values. In this recording that entry is OutputKey `readBack.Stored` with OutputValue `['final']`; the fixed part of the requirement is that every document-level runbook output appears as its own RecordOutput under its `<step>.<output>` key, while the key name and the values are the runbook's and the automation run's own (`readBack.Stored` / `['final']` are this recording's values filling that template, not literals to hard-code). HTTP status for the read is 200 in both the recording and the emulator.

Emulator: replay of fixture servicecatalog-service-action-execute-on-provisioned-product, step task#17, answers 200 but its RecordOutputs list contains no entry for the runbook's declared output at all — the replay reports `$.RecordOutputs[2]: missing (expected {'OutputKey': 'readBack.Stored', 'OutputValue': "['final']"}, got {'OutputKey': 'AutomationExecutionID', 'OutputValue': '<an execution id>', 'Description': 'The execution id for SSM automation.'})`, i.e. the position AWS fills with the automation's own output is occupied by the AutomationExecutionID entry because the automation-output entries were never emitted. The record therefore reports what was executed and which automation was started, but nothing of what that automation produced, even though it reached the same terminal record status the recording shows.

Hypothesis (mechanism, neither stated by the model nor by the recording): the record's automation outputs are only ever written when the execution is SETTLED against Systems Manager — crate::state::settle_service_action_executions collects only records whose status(now) is still RECORD_STATUS_CREATED and whose ServiceActionExecution.automation_ended is false, and crate::state::settle_service_action_execution copies AutomationProgress::Ended{outputs} into ServiceActionExecution.automation_outputs. The record is minted with completed_at = now + PROVISIONING_COMPLETES_AFTER, so once that clock-owed completion falls due the record reads terminal and is excluded from settling forever, leaving automation_outputs empty; crate::state::service_action_record_outputs then emits only the stack-resource entry, ProvisionedProductActionId and AutomationExecutionID. The Systems Manager side does compute document-level outputs (AutomationExecutionRecord::projected_outputs, services/service-com-amazonaws-ssm-amazonssm/src/state/automation.rs), so the second candidate seam is whether the parked aws:executeAwsApi-style step that produces the declared output records its Outputs before the record settles.

Why: RecordOutputs is how a client learns the RESULT of a self-service action — the values the runbook's steps produced and that the action exists to return. A client that executes an action, polls DescribeRecord to the terminal status and then reads its own output by the `<step>.<output>` key the runbook declares finds no such entry at all: it cannot distinguish 'the automation produced nothing' from 'the automation's result was dropped', and any workflow that chains the action's output into a later step (a read-back value, a generated identifier, a computed name) breaks on a response the emulator nonetheless reports as a successful record.

Fix: the self-service-action execution record's output assembly and the state that feeds it — crate::state::service_action_record_outputs plus the settling path crate::state::settle_service_action_executions / CatalogState::settle_service_action_execution in services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/src/state/service_actions.rs, and, if the automation's outputs are not being reported to it, the automation progress seam in src/state/service_action_automation.rs (automation_progress) together with the Systems Manager execution-output projection it reads. A record that has settled on an ENDED automation must carry one RecordOutput per output that automation reported, under the runbook's own `<step>.<output>` key and with the values the run produced, alongside the existing resource, ProvisionedProductActionId and AutomationExecutionID entries.

Traces: servicecatalog-service-action-execute-on-provisioned-product#task#17.

Related, not covering: open issue 20261214T113635Z-servicecatalog-a-plan-execution-s-record-is-stored.md concerns the stored RecordType of a PLAN execution's record, and 20261217T090355Z-servicecatalog-service-action-association-refusal-lower-cases-the.md concerns the wording of a service-action association refusal; neither covers a service-action execution record's RecordOutputs.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (emulator_up true, bootstrap_signal false; 435 steps, 402 passed, score 92.4%). This cluster is the only divergence of the run that is neither blocked by an unimplemented operation (stub_path empty) nor OWNED by an open issue (owned_by empty).

[mismatch] fixture servicecatalog-service-action-execute-on-provisioned-product, step task#17, service servicecatalog, operation DescribeRecord:
  expected status 200, actual status 200
  $.RecordOutputs[2]: missing (expected {'OutputKey': 'readBack.Stored', 'OutputValue': "['final']"}, got {'OutputKey': 'AutomationExecutionID', 'OutputValue': 'bffc2a52-691a-4d8d-9c2a-718bf27264e7', 'Description': 'The execution id for SSM automation.'})
  divergence_key: service=servicecatalog|DescribeRecord|status=200->200|keys=$.RecordOutputs[2]
  affected: servicecatalog-service-action-execute-on-provisioned-product#task#17 (affected_count 1)

The expected entry's OutputKey 'readBack.Stored' is the `<step>.<output>` name the runbook of this fixture's self-service action declares as a document-level output, and "['final']" is the bracketed, single-quoted rendering of the list of values that step produced; both are this run's values for a template whose FIXED part is 'one RecordOutput per document-level runbook output, keyed by <step>.<output>'. The automation execution id quoted above is a per-run value and is not part of any requirement. The emulator reports the resource entry and ProvisionedProductActionId correctly (indices 0 and 1 matched) and reports AutomationExecutionID — only the automation's own outputs are absent.

Source evidence:
  services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/src/state/service_actions.rs, lines 123-166: service_action_record_outputs emits the stack-ARN entry, ProvisionedProductActionId, then one entry per executed.automation_outputs, then AutomationExecutionID — so an empty automation_outputs yields exactly the three-entry list the replay observed.
  Same file, lines 230-261: settle_service_action_executions filters records to status(now) == RECORD_STATUS_CREATED and automation_ended == false; lines 272-304: only AutomationProgress::Ended writes executed.automation_outputs.
  services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/src/ops/execute_provisioned_product_service_action.rs, lines 274 and 291-299: the record is minted with completed_at = now + PROVISIONING_COMPLETES_AFTER and automation_outputs: Default::default().
  services/service-com-amazonaws-ssm-amazonssm/src/state/automation.rs, lines 2570-2596: AutomationExecutionRecord::projected_outputs does compute the runbook's document-level `<step>.<output>` outputs, so the values exist on the Systems Manager side.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it (servicecatalog is bootstrapped; get_bootstrap_status() reports no pending services).
2. Create a product with a CloudFormation provisioning artifact and provision it; wait for the provisioned product to reach AVAILABLE.
3. CreateServiceAction with DefinitionType SSM_AUTOMATION and a Definition whose Name is an Automation runbook this account holds that declares at least one document-level output of the form `<step>.<output>` (e.g. a step named readBack whose Stored output the runbook declares), then AssociateServiceActionWithProvisioningArtifact for the provisioned product's ProductId/ProvisioningArtifactId.
4. Call ExecuteProvisionedProductServiceAction(ProvisionedProductId, ServiceActionId, ExecuteToken) and keep RecordDetail.RecordId.
5. Poll DescribeRecord(Id=<that RecordId>) until RecordDetail.Status is terminal, then inspect RecordOutputs. The emulator returns 200 with only the stack-resource entry, ProvisionedProductActionId and AutomationExecutionID: there is NO entry whose OutputKey is the runbook's `<step>.<output>` name. AWS additionally reports one RecordOutput per document-level runbook output, carrying the values the automation produced, stated as a bracketed list of single-quoted values.
6. Cross-check the automation itself: GetAutomationExecution(AutomationExecutionId=<the AutomationExecutionID output value>) reports the ended automation and its Outputs — those are the values the record must carry.
7. Re-replay fixture servicecatalog-service-action-execute-on-provisioned-product, step task#17, to confirm the fix; it must pass.
