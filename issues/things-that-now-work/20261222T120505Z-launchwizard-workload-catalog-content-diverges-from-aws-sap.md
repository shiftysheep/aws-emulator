Issue-Source: trace-sweep-divergence
Issue-Trace: launch-wizard-workload-catalog-discovery
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: launch-wizard-workload-catalog-discovery
Issue-Shape-Id: com.amazonaws.launchwizard#LaunchWizard
Issue-Key: launchwizard|GetWorkload|2xx->2xx|$.workload.documentationUrl
Issue-Key: launchwizard|ListWorkloadDeploymentPatterns|2xx->2xx|$.workloadDeploymentPatterns[*]
Issue-Key: launchwizard|GetWorkloadDeploymentPattern|2xx->2xx|$.workloadDeploymentPattern.deploymentPatternVersionName
Issue-Key: launchwizard|GetWorkloadDeploymentPattern|2xx->2xx|$.workloadDeploymentPattern.workloadVersionName
Issue-Finder-Service: com.amazonaws.launchwizard#LaunchWizard
Issue-Trace-Services: com.amazonaws.launchwizard#LaunchWizard
Issue-Commit: ea33e9c8cd4141a1f94d21c8762a57a57b80e200

# launchwizard workload catalog content diverges from AWS: SAP documentationUrl and SapHanaHA pattern version

> _Note: this issue was identified against the code base at commit `ea33e9c8cd4141a1f94d21c8762a57a57b80e200`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkload

## Description
The emulator's built-in Launch Wizard workload catalog serves content that does not match the catalog AWS serves. All three read paths of the catalog (GetWorkload, ListWorkloadDeploymentPatterns, GetWorkloadDeploymentPattern) answer 200 with a well-formed body, so nothing fails loudly; the VALUES inside the catalog records are wrong. 3 causes, all in launchwizard, all on fixture launch-wizard-workload-catalog-discovery.

Cause 1 of 3 - GetWorkload returns a documentationUrl pointing into a doc set that is not Launch Wizard's (fixture launch-wizard-workload-catalog-discovery, step task#2).
AWS: Smithy: GetWorkload input workloadName (@required, @length 1..100, @pattern ^[A-Za-z][a-zA-Z0-9-_]*$) -> output WorkloadData; WorkloadData.documentationUrl is doc'd only as "The URL of a workload document.", so the value itself is recorded behavior only. The recording shows AWS answering GetWorkload for the catalog workload named "SAP" with a documentationUrl rooted in the Launch Wizard user guide: the fixed part of the value is the host-plus-doc-set prefix https://docs.aws.amazon.com/launchwizard/latest/userguide/ and the variable part is the per-workload page name (for the SAP workload, launch-wizard-sap.html). The requirement is that every catalog workload's documentationUrl resolve inside Launch Wizard's own documentation set (docs.aws.amazon.com/launchwizard/...), not inside a per-workload doc set.
Emulator: answers 200 but with documentationUrl https://docs.aws.amazon.com/launchwizard-sap/latest/userguide/lw-sap-what-is.html - a different doc-set segment ("launchwizard-sap") and a different page name, which the replay classifies as host_not_own because the URL does not live under the service's own documentation root.
Why: a console or client that deep-links a user from the workload catalog to its documentation sends them to a URL that is not the workload's documentation page, so catalog-driven help links break for every consumer of GetWorkload.
Fix: the launchwizard workload-catalog seed data that backs GetWorkload's handler - the documentationUrl field of the catalog's workload records.
Traces: launch-wizard-workload-catalog-discovery#task#2.

Cause 2 of 3 - ListWorkloadDeploymentPatterns reports a different deployment-pattern version than the catalog pins (fixture launch-wizard-workload-catalog-discovery, step task#3).
AWS: Smithy: ListWorkloadDeploymentPatterns input workloadName (@required) -> output workloadDeploymentPatterns: WorkloadDeploymentPatternDataSummaryList; WorkloadDeploymentPatternDataSummary.workloadVersionName and .deploymentPatternVersionName are @length 5..30 @pattern ^(([A-Za-z0-9][a-zA-Z0-9-]*)|(\d+\.\d+\.\d+))$. The model does not fix which version a catalog pattern is at, so the version value is recorded behavior only: the recording shows the SAP workload's SapHanaHA pattern summarised with deploymentPatternVersionName 1.0.27 and status ACTIVE. The requirement is that the catalog pin ONE version per pattern and that the list summary report that same pinned version - the summary must be the same record the per-pattern read returns.
Emulator: answers 200 with a SapHanaHA summary whose workloadVersionName and deploymentPatternVersionName are both 1.0.39, so the catalog entry the corpus pins (deploymentPatternVersionName 1.0.27) is absent from the list; the replay reports $.workloadDeploymentPatterns[0]: missing.
Why: a client that enumerates the catalog to pick a pattern version, then passes that version on to a deployment, is handed a version string the rest of the catalog does not describe; version-pinned automation selects a pattern that does not exist as recorded.
Fix: the launchwizard workload-catalog seed data backing ListWorkloadDeploymentPatterns - the version fields of the deployment-pattern records.
Traces: launch-wizard-workload-catalog-discovery#task#3.

Cause 3 of 3 - GetWorkloadDeploymentPattern reports the same wrong version on both version members (fixture launch-wizard-workload-catalog-discovery, step task#4).
AWS: Smithy: GetWorkloadDeploymentPattern input workloadName + deploymentPatternName (both @required; deploymentPatternName @length 1..256 @pattern ^[A-Za-z0-9][a-zA-Z0-9-]*$) -> output workloadDeploymentPattern: WorkloadDeploymentPatternData, whose workloadVersionName and deploymentPatternVersionName carry the same @length 5..30 / version @pattern as the summary shape. Value is recorded behavior only: the recording shows the SAP/SapHanaHA pattern read back with workloadVersionName and deploymentPatternVersionName both 1.0.27, i.e. identical to the version the list operation reported for the same pattern.
Emulator: answers 200 with workloadVersionName 1.0.39 and deploymentPatternVersionName 1.0.39.
Why: the single-pattern read disagrees with the recorded catalog, so a client that resolves a pattern by name and then references its version (for a deployment request or for a pinned configuration) carries a version the recorded AWS catalog never published.
Fix: the launchwizard workload-catalog seed data backing GetWorkloadDeploymentPattern - the same pattern records as cause 2, so both reads project one pinned version.
Traces: launch-wizard-workload-catalog-discovery#task#4.

No existing open issue covers launchwizard (list_existing_issues for 'launchwizard' returned none); the open 'workload'-matching issues all belong to eks, iam, cloudformation and sagemaker and are unrelated.

## Evidence
Replay of trace set simparity-wire-aws-v1 (33 steps, 30 passed, 3 mismatched, score 90.9%); emulator up (/__admin/health 200).

Cause 1 - GetWorkload, expected 200 / actual 200, key $.workload.documentationUrl:
  expected 'https://docs.aws.amazon.com/launchwizard/latest/userguide/launch-wizard-sap.html'
  actual   'https://docs.aws.amazon.com/launchwizard-sap/latest/userguide/lw-sap-what-is.html'
  verdict mismatch, detail: host_not_own
  divergence_key: service=launchwizard|GetWorkload|status=200->200|keys=$.workload.documentationUrl

Cause 2 - ListWorkloadDeploymentPatterns, expected 200 / actual 200, key $.workloadDeploymentPatterns[0]: missing
  expected element {'workloadName': 'SAP', 'deploymentPatternName': 'SapHanaHA', 'deploymentPatternVersionName': '1.0.27', 'status': 'ACTIVE'}
  actual element   {'workloadName': 'SAP', 'deploymentPatternName': 'SapHanaHA', 'workloadVersionName': '1.0.39', 'deploymentPatternVersionName': '1.0.39', 'displayName': 'SAP HANA database cross AZ high availability deployment', 'description': 'Deploy SAP HANA with high availability configured across two Availability Zones.', 'status': 'ACTIVE', 'accountConstraints': []}
  divergence_key: service=launchwizard|ListWorkloadDeploymentPatterns|status=200->200|keys=$.workloadDeploymentPatterns[0]

Cause 3 - GetWorkloadDeploymentPattern, expected 200 / actual 200:
  $.workloadDeploymentPattern.deploymentPatternVersionName: value_mismatch (expected '1.0.27', got '1.0.39')
  $.workloadDeploymentPattern.workloadVersionName: value_mismatch (expected '1.0.27', got '1.0.39')
  divergence_key: service=launchwizard|GetWorkloadDeploymentPattern|status=200->200|keys=$.workloadDeploymentPattern.deploymentPatternVersionName,$.workloadDeploymentPattern.workloadVersionName

In every case the status line and the response envelope are correct; only the catalog values inside the 200 body diverge.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Replay fixture launch-wizard-workload-catalog-discovery (trace set simparity-wire-aws-v1).
3. Step task#2 - POST /getWorkload with {"workloadName": "SAP"}: the 200 body's $.workload.documentationUrl points at the launchwizard-sap doc set instead of the launchwizard user guide.
4. Step task#3 - POST /listWorkloadDeploymentPatterns with {"workloadName": "SAP"}: the SapHanaHA summary reports deploymentPatternVersionName/workloadVersionName 1.0.39 instead of the pinned 1.0.27, so the recorded catalog element is missing from $.workloadDeploymentPatterns.
5. Step task#4 - POST /getWorkloadDeploymentPattern with {"workloadName": "SAP", "deploymentPatternName": "SapHanaHA"}: $.workloadDeploymentPattern.workloadVersionName and .deploymentPatternVersionName are both 1.0.39 instead of 1.0.27.
6. Re-replay the same fixture steps (task#2, task#3, task#4) after fixing the catalog seed data to confirm all three causes close.
