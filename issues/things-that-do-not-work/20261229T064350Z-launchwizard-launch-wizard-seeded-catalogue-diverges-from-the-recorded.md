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
Issue-Key: launchwizard|ListDeploymentPatternVersions|2xx->2xx|$.deploymentPatternVersions[*]
Issue-Finder-Service: com.amazonaws.launchwizard#LaunchWizard
Issue-Trace-Services: com.amazonaws.launchwizard#LaunchWizard
Issue-Commit: c7c0273c26741edb7d81fad348646cfb28cb8978

# Launch Wizard seeded catalogue diverges from the recorded SAP catalogue rows

> _Note: this issue was identified against the code base at commit `c7c0273c26741edb7d81fad348646cfb28cb8978`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkload

## Description
Four causes, all in the service-owned Launch Wizard reference catalogue that the read-only catalogue operations project. Every step answers HTTP 200 with a well-formed body; what diverges is the catalogue CONTENT and, in one case, a member the model does not declare. The whole bundle is one service (launchwizard) and one fixture (launch-wizard-workload-catalog-discovery). No existing open issue names launchwizard.

Cause 1 of 4: GetWorkload reports the wrong documentationUrl for the SAP workload (fixture launch-wizard-workload-catalog-discovery, step task#2).
AWS: Smithy: GetWorkload -> GetWorkloadOutput$workload (WorkloadData); WorkloadData$documentationUrl is "The URL of a workload document" - a plain String with no modeled value, so this is recorded behavior only. The recording shows the SAP entry publishing the Launch Wizard user-guide page for SAP (host docs.aws.amazon.com, path /launchwizard/latest/userguide/launch-wizard-sap.html). The document address is per-catalogue-entry metadata published WITH the row, not a slug derived from the entry name.
Emulator: returns the separate SAP-only guide instead - documentationUrl 'https://docs.aws.amazon.com/launchwizard-sap/latest/userguide/lw-sap-what-is.html' where the recording carries 'https://docs.aws.amazon.com/launchwizard/latest/userguide/launch-wizard-sap.html'. The replay reports this as $.workload.documentationUrl host_not_own, i.e. it is a foreign address compared literally, not one of this emulator's own endpoints.
Why: a client that surfaces or follows the workload document link (console-style catalogue browsers, docs deep-links) sends the user to a different guide than AWS publishes for that workload, and any client asserting on the published document address for the workload fails.
Fix: the seeded workload row for SAP in this service's catalogue state (the documentation_url field of the SAP entry) - the value is wrong for that row, not the projection, which reads the member straight off the entry.
Traces: launch-wizard-workload-catalog-discovery#task#2.

Cause 2 of 4: ListWorkloadDeploymentPatterns reports the wrong published version for the SAP/SapHanaHA pattern summary, and carries members the recorded summary does not (fixture launch-wizard-workload-catalog-discovery, step task#3).
AWS: Smithy: ListWorkloadDeploymentPatterns -> workloadDeploymentPatterns (WorkloadDeploymentPatternDataSummaryList of WorkloadDeploymentPatternDataSummary), whose members are workloadName, deploymentPatternName, workloadVersionName, deploymentPatternVersionName, displayName, description, status, statusMessage, accountConstraints. Which version a pattern summary names is not modeled, so recorded behavior only: the recording's summary for workloadName SAP / deploymentPatternName SapHanaHA names deploymentPatternVersionName 1.0.27 with status ACTIVE, and carries only workloadName, deploymentPatternName, deploymentPatternVersionName and status - it omits workloadVersionName, displayName, description and accountConstraints.
Emulator: the summary for the same pattern names deploymentPatternVersionName 1.0.39 and workloadVersionName 1.0.39 (the head of its seeded version line), and additionally emits displayName, description and an empty accountConstraints list, so the recorded item is not present in the list at all (replay: $.workloadDeploymentPatterns[0] missing).
Why: the version a client reads out of the pattern listing is the version it then passes to the per-pattern reads and to CreateDeployment. A listing that names a version the recorded catalogue does not publish makes every downstream catalogue read and deployment request quote a non-existent pattern version, and a client that compares the listing's summary against the per-pattern read sees two different catalogues.
Fix: the seeded SAP catalogue row's version line and the pattern-summary projection in this service's catalogue state - the published (newest) version seeded for SAP/SapHanaHA, and which optional summary members the projection fills for a row the recorded service reports without them.
Traces: launch-wizard-workload-catalog-discovery#task#3.

Cause 3 of 4: GetWorkloadDeploymentPattern reports the wrong workloadVersionName and deploymentPatternVersionName for SAP/SapHanaHA (fixture launch-wizard-workload-catalog-discovery, step task#4).
AWS: Smithy: GetWorkloadDeploymentPattern takes only workloadName and deploymentPatternName (no version input) and returns workloadDeploymentPattern (WorkloadDeploymentPatternData) whose workloadVersionName and deploymentPatternVersionName are @length 5..30, pattern ^(([A-Za-z0-9][a-zA-Z0-9-]*)|(\d+\.\d+\.\d+))$. Because the request names no version, the response states the version the catalogue PUBLISHES for that pattern; recorded behavior only: the recording states 1.0.27 for both members.
Emulator: states 1.0.39 for both ($.workloadDeploymentPattern.deploymentPatternVersionName and $.workloadDeploymentPattern.workloadVersionName value_mismatch, expected 1.0.27, got 1.0.39) - the same head-of-line version Cause 2 reports, so the two reads agree with each other and disagree with AWS.
Why: this operation is the documented way to discover the specifications required to create a deployment for a pattern; a client that records the version alongside the specification set keys its deployment to a version the real catalogue does not publish.
Fix: same seeded SAP version line in this service's catalogue state as Cause 2 - the published version the per-pattern read projects.
Traces: launch-wizard-workload-catalog-discovery#task#4.

Cause 4 of 4: ListDeploymentPatternVersions reports version entries the recording does not carry, each with an unmodeled featureFlags member (fixture launch-wizard-workload-catalog-discovery, step task#5).
AWS: Smithy: ListDeploymentPatternVersions -> deploymentPatternVersions (DeploymentPatternVersionDataSummaryList of DeploymentPatternVersionDataSummary). That shape declares EXACTLY five members: deploymentPatternVersionName, description, documentationUrl, workloadName, deploymentPatternName. There is no featureFlags member anywhere in the shape, so serializing one is unmodeled on the wire regardless of the catalogue's contents. Which versions the listing returns is recorded behavior only: for this request the recorded response carries no entry at the positions the emulator fills.
Emulator: returns four entries at $.deploymentPatternVersions[0..3] (deploymentPatternVersionName 1.0.39, 1.0.27, 1.0.1, 1.0.0 for SAP/SapHanaHA), all reported as extra against the recording, and each entry carries a featureFlags object (cloudFormationOutput/modifyDeployments/postDeploymentSteps status plus updateFromVersion) that the output shape does not declare.
Why: a strict SDK deserializer rejects or drops the unknown featureFlags member, and a client that enumerates the pattern's versions from this listing - to pick an update target, or to validate a version before CreateDeployment/UpdateDeployment - is offered versions the real catalogue does not publish, so the versions it selects do not exist on AWS.
Fix: the seeded version line for the SAP/SapHanaHA pattern in this service's catalogue state (which versions are published), and the DeploymentPatternVersionDataSummary projection that builds each page entry (it must emit only the five modeled members; the capability block has no modeled home in this output).
Traces: launch-wizard-workload-catalog-discovery#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200): 33 steps, 29 passed, 4 mismatched, score 87.9%. All four mismatches are service launchwizard, fixture launch-wizard-workload-catalog-discovery, each HTTP 200 expected and HTTP 200 actual - the divergence is in the body.

1) task#2 GetWorkload - $.workload.documentationUrl: host_not_own
   expected 'https://docs.aws.amazon.com/launchwizard/latest/userguide/launch-wizard-sap.html'
   actual   'https://docs.aws.amazon.com/launchwizard-sap/latest/userguide/lw-sap-what-is.html'
   Seeded at the SAP row's documentation_url in services/service-com-amazonaws-launchwizard-launchwizard/src/state/catalogue.rs (around line 1746).

2) task#3 ListWorkloadDeploymentPatterns - $.workloadDeploymentPatterns[0]: missing
   expected {'workloadName': 'SAP', 'deploymentPatternName': 'SapHanaHA', 'deploymentPatternVersionName': '1.0.27', 'status': 'ACTIVE'}
   actual   {'workloadName': 'SAP', 'deploymentPatternName': 'SapHanaHA', 'workloadVersionName': '1.0.39', 'deploymentPatternVersionName': '1.0.39', 'displayName': 'SAP HANA database cross AZ high availability deployment', 'description': 'Deploy SAP HANA with high availability configured across two Availability Zones.', 'status': 'ACTIVE', 'accountConstraints': []}

3) task#4 GetWorkloadDeploymentPattern - two value_mismatch:
   $.workloadDeploymentPattern.deploymentPatternVersionName expected '1.0.27', got '1.0.39'
   $.workloadDeploymentPattern.workloadVersionName        expected '1.0.27', got '1.0.39'

4) task#5 ListDeploymentPatternVersions - $.deploymentPatternVersions[0..3]: extra (expected None), got entries for versions 1.0.39, 1.0.27, 1.0.1 and 1.0.0, each carrying a featureFlags object: {'cloudFormationOutput': {'configuration': {'fields': []}, 'status': 'DISABLED'}, 'modifyDeployments': {'status': 'DISABLED'}, 'postDeploymentSteps': {'status': 'DISABLED'}, 'updateFromVersion': []}.
   Smithy DeploymentPatternVersionDataSummary declares only deploymentPatternVersionName, description, documentationUrl, workloadName, deploymentPatternName - featureFlags is not a member of the shape.

Common seed behind causes 2-4: the SAP row seeds versions &["1.0.39", "1.0.27", "1.0.1", "1.0.0"] (newest first = published) in services/service-com-amazonaws-launchwizard-launchwizard/src/state/catalogue.rs (around line 1759); the recorded catalogue publishes 1.0.27 for SAP/SapHanaHA. The projections that report it are DeploymentPattern::summary_of and the workload/pattern projections in services/service-com-amazonaws-launchwizard-launchwizard/src/state.rs (summary_of around line 503 sets feature_flags).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus: replay_wire_corpus() for trace set simparity-wire-aws-v1.
2. Fixture launch-wizard-workload-catalog-discovery walks the Launch Wizard catalogue for workload SAP:
   - step task#2: POST /getWorkload {"workloadName":"SAP"} -> compare $.workload.documentationUrl (Cause 1).
   - step task#3: POST /listWorkloadDeploymentPatterns {"workloadName":"SAP"} -> compare the SapHanaHA entry of $.workloadDeploymentPatterns (Cause 2).
   - step task#4: POST /getWorkloadDeploymentPattern {"workloadName":"SAP","deploymentPatternName":"SapHanaHA"} -> compare $.workloadDeploymentPattern.workloadVersionName and .deploymentPatternVersionName (Cause 3).
   - step task#5: POST /listDeploymentPatternVersions for SAP/SapHanaHA as the fixture records it -> compare $.deploymentPatternVersions (Cause 4).
3. Each step answers 200; diff the body against the recorded response. All four diverge as listed in the evidence.
4. After fixing, re-replay launch-wizard-workload-catalog-discovery steps task#2, task#3, task#4 and task#5 - all four must pass before this issue is closed.
