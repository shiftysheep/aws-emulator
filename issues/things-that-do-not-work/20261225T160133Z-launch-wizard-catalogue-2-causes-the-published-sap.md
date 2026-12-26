Issue-Source: trace-sweep-divergence
Issue-Trace: launch-wizard-catalog-list-workloads
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: launch-wizard-catalog-list-workloads launch-wizard-catalog-list-workload-deployment-patterns
Issue-Shape-Id: com.amazonaws.launchwizard#LaunchWizard
Issue-Key: launch-wizard|ListWorkloads|2xx->2xx|$.workloads[*]
Issue-Key: launch-wizard|ListWorkloads|2xx->2xx|$.workloads[*].documentationUrl
Issue-Key: launch-wizard|ListWorkloadDeploymentPatterns|2xx->2xx|$.workloadDeploymentPatterns[*]
Issue-Finder-Service: com.amazonaws.launchwizard#LaunchWizard
Issue-Trace-Services: com.amazonaws.launchwizard#LaunchWizard
Issue-Commit: 92f8b6cb262a1f5c92c297e86590f47d59d1f0c1

# launch-wizard catalogue: 2 causes — the published SAP row diverges (documentation page, publication order, pattern version)

> _Note: this issue was identified against the code base at commit `92f8b6cb262a1f5c92c297e86590f47d59d1f0c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWorkloads

## Description
The service-owned Launch Wizard reference catalogue the emulator seeds does not match the catalogue AWS publishes. Both read-only catalogue operations answer HTTP 200 with a well-formed body, so nothing fails loudly — the ROWS are wrong. Two causes, both rooted in the seeded SAP catalogue entry and the order the catalogue is published in.

Cause 1 of 2 — ListWorkloads publishes the catalogue in a different order and publishes the SAP entry's documentation page as a general user-guide page.
AWS: Smithy ListWorkloads -> ListWorkloadsOutput$workloads (WorkloadDataSummaryList), HTTP 200, POST /listWorkloads, paginated (items: workloads). The model declares no ordering trait and WorkloadDataSummary declares only workloadName/displayName/status/accountConstraints, so the order of the list and the description/documentationUrl/workloadOwnerDisplayName members are recorded behavior only. The recording shows the catalogue reporting the SAP entry FIRST (workloads[0]) and the Remote Desktop Gateway entry at workloads[2], and shows the SAP entry's documentationUrl as the address of the SAP-specific Launch Wizard guide (the launchwizard-sap documentation set, page lw-sap-what-is.html) rather than a page of the general launchwizard user guide.
Emulator: the same request returns the entries in the catalogue table's own order — workloads[0] is the MicrosoftActiveDirectory entry, and the SAP entry is pushed to workloads[2] where AWS publishes the RDGW entry; the SAP entry it does publish carries documentationUrl pointing at the general launchwizard user guide's launch-wizard-sap.html page instead of the SAP guide's page. Status matches (200 -> 200); the divergence is in $.workloads[0], $.workloads[2] and $.workloads[2].documentationUrl.
Why: ListWorkloads is the discovery entry point a client uses before ListWorkloadDeploymentPatterns and CreateDeployment. A client that reads the first published entry, or that drives a UI from the published order, selects a different workload than it would against AWS, and a client that follows documentationUrl is sent to a page that is not the one the entry publishes.
Fix: the seeded catalogue's SAP row and the order the catalogue rows are published in — the state's catalogue table and the publication-order accessor ListWorkloads pages over, not the handler's pagination.
Traces: launch-wizard-catalog-list-workloads#task#1.

Cause 2 of 2 — every SAP deployment pattern reports a stale workload/pattern version.
AWS: Smithy ListWorkloadDeploymentPatterns(workloadName required, pattern ^[A-Za-z][a-zA-Z0-9-_]*$) -> WorkloadDeploymentPatternDataSummaryList, HTTP 200, POST /listWorkloadDeploymentPatterns. workloadVersionName and deploymentPatternVersionName are WorkloadVersionName/DeploymentPatternVersionName (len 5..30, ^(([A-Za-z0-9][a-zA-Z0-9-]*)|(\d+\.\d+\.\d+))$); the model fixes no value, so the published version is recorded behavior only. For workloadName=SAP the recording reports EVERY pattern of the entry (SapHanaHA, SapHanaMulti, SapHanaSingle and their NetWeaver siblings — all eight rows) at the entry's current catalogue version, and both workloadVersionName and deploymentPatternVersionName carry that same version.
Emulator: all eight rows come back at the version the seeded SAP row states as its newest (1.0.27 in this checkout) rather than the version the corpus records (1.0.39), for both workloadVersionName and deploymentPatternVersionName. Pattern names, display names, descriptions, status ACTIVE and accountConstraints all match; only the version pair diverges, on every element of the list ($.workloadDeploymentPatterns[0] through [7]).
Why: the version string is not cosmetic — it is what a client carries into GetWorkloadDeploymentPattern and CreateDeployment to pin a deployment. A client that reads the version from the listing and submits it back is pinning a version AWS's catalogue does not publish for that entry, and a client that compares against the published version concludes the catalogue is behind.
Fix: the seeded SAP catalogue row's version line in the service state's catalogue table (the first entry of its versions list is what the patterns are published at); the listing handler itself reads the row correctly.
Traces: launch-wizard-catalog-list-workload-deployment-patterns#task#3.

No open issue covers launch-wizard; this is the first filing for the service.

## Evidence
Replay of trace set simparity-wire-aws-v1: 33 steps, 31 passed, 2 mismatched (score 93.9%), emulator up and serving.

Cause 1 — fixture launch-wizard-catalog-list-workloads, step task#1, ListWorkloads, expected 200 / actual 200, verdict mismatch:
  $.workloads[0]: expected {'workloadName': 'SAP', 'displayName': 'SAP', 'status': 'ACTIVE', 'accountConstraints': [], 'description': 'AWS Launch Wizard for SAP is a service that guides you through the sizing, configuration, and deployment of SAP applications on AWS.', 'documentationUrl': 'https://docs.aws.amazon.com/launchwizard-sap/latest/userguide/lw-sap-what-is.html'}
                 got      {'workloadName': 'MicrosoftActiveDirectory', 'displayName': 'Microsoft Active Directory', 'status': 'ACTIVE', 'accountConstraints': [], 'description': 'AWS Launch Wizard for Active Directory guides you through sizing, configuration, and deployment of Microsoft Active Directory (AD) workloads on EC2.', 'documentationUrl': 'https://docs.aws.amazon.com/launchwizard/latest/userguide/launch-wizard-active-directory-landing.html', 'workloadOwnerDisplayName': 'AWS Launch Wizard'}
  $.workloads[2]: expected the 'RDGW' / 'Remote Desktop Gateway' entry, got the 'SAP' entry
  $.workloads[2].documentationUrl: emulator serves the general-guide page (launchwizard/latest/userguide/launch-wizard-sap.html) where the recording serves the SAP guide page (launchwizard-sap/latest/userguide/lw-sap-what-is.html)
  Divergence key: service=launch-wizard|ListWorkloads|status=200->200|keys=$.workloads[0],$.workloads[2],$.workloads[2].documentationUrl

Cause 2 — fixture launch-wizard-catalog-list-workload-deployment-patterns, step task#3, ListWorkloadDeploymentPatterns, expected 200 / actual 200, verdict mismatch:
  $.workloadDeploymentPatterns[0] (SapHanaHA): expected workloadVersionName '1.0.39' / deploymentPatternVersionName '1.0.39', got '1.0.27' / '1.0.27'
  $.workloadDeploymentPatterns[1] (SapHanaMulti): expected '1.0.39'/'1.0.39', got '1.0.27'/'1.0.27'
  $.workloadDeploymentPatterns[2] (SapHanaSingle): expected '1.0.39'/'1.0.39', got '1.0.27'/'1.0.27'
  ... same divergence on every element through [7]
  Divergence key: service=launch-wizard|ListWorkloadDeploymentPatterns|status=200->200|keys=$.workloadDeploymentPatterns[0]..[7]

Source of both: services/service-com-amazonaws-launchwizard-launchwizard/src/state/catalogue.rs — the SAP SeededWorkload at line 1861 states documentation_url = "https://docs.aws.amazon.com/launchwizard/latest/userguide/launch-wizard-sap.html" (lines 1873-1876) and versions = ["1.0.27", "1.0.1", "1.0.0"] (line 1885), whose first element is the version its eight patterns (lines 1897-1994) are published at. The publication order ListWorkloads pages over is the table's order (services/service-com-amazonaws-launchwizard-launchwizard/src/ops/list_workloads.rs lines 160-168, workloads_in_publication_order).

## Steps to Reproduce
1. git clone the repo and build/boot the emulator.
2. Replay fixture launch-wizard-catalog-list-workloads, step task#1: POST /listWorkloads (no body members). Observe HTTP 200 whose $.workloads[0] is the MicrosoftActiveDirectory entry instead of the SAP entry, whose $.workloads[2] is the SAP entry instead of the RDGW entry, and whose SAP entry's documentationUrl names the general launchwizard user-guide page rather than the SAP guide page.
3. Replay fixture launch-wizard-catalog-list-workload-deployment-patterns, step task#3: POST /listWorkloadDeploymentPatterns with {"workloadName": "SAP"}. Observe HTTP 200 in which every element of $.workloadDeploymentPatterns reports workloadVersionName and deploymentPatternVersionName as the seeded 1.0.27 rather than the recorded 1.0.39.
4. Both steps report verdict=mismatch with expected_status 200 and actual_status 200 — only the body rows diverge.
