Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup-external.agent-download-rejects-unlisted-platform
Issue-Shape-Id: com.amazonaws.backupexternal#BackupExternal
Issue-Key: backup-external.agent-download-rejects-unlisted-platform|run#4|AssertionError|assert got == ("ResourceNotFoundException", _NO_AGENT), (
Issue-Finder-Service: com.amazonaws.backupexternal#BackupExternal
Issue-Trace-Services: com.amazonaws.backupexternal#BackupExternal
Issue-Commit: 730cc24ffc7d60da8fd3acd120d6185223ec15e8

# backup-external GetAgentDownload answers a nodeless appliance with "Agent not found" instead of AWS's "No compatible agent found for the specified appliance"

> _Note: this issue was identified against the code base at commit `730cc24ffc7d60da8fd3acd120d6185223ec15e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAgentDownload

## Description
ONE cause. The HTTP status (404) and the error code (ResourceNotFoundException) are both correct; only the message text diverges, so the refusal happens but no client can recognise which refusal it is.

Cause 1 of 1: GetAgentDownload's no-agent ResourceNotFoundException message is the emulator's own terse wording, not AWS's sentence.

AWS: Smithy GetAgentDownload (GET /appliances/appliance/{ApplianceArn}/agent, success 200) declares ResourceNotFoundException (errorKind client, httpError 404) and requires ApplianceArn (@length max 256, @pattern ^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:appliance:[a-zA-Z0-9-]{36}$) plus Platform (enum AgentPlatform: WINDOWS | LINUX_RPM | LINUX_SUSE_RPM | LINUX_DEB | LINUX_SCRIPT). The model does not state the message text, so this is recorded behavior only: for an appliance that exists but has no nodes — therefore no agent build to serve — AWS answers, for EVERY allowed platform value, status 404, code ResourceNotFoundException and $.Message = "No compatible agent found for the specified appliance". That message is entirely FIXED text: it interpolates nothing from the request (no appliance ARN, no appliance id, no platform) and nothing from service state, and it carries no trailing period.

Emulator: answers 404/ResourceNotFoundException with $.Message = "Agent not found" — a different, shorter sentence. Built by agent_not_found() from the constant AGENT_NOT_FOUND_MESSAGE in the GetAgentDownload handler (see Traces for file/line). The replay shows the first allowed platform tried, WINDOWS, on an appliance created with no nodes, answered ('ResourceNotFoundException', 'Agent not found') where ('ResourceNotFoundException', 'No compatible agent found for the specified appliance') was expected; since the nodeless branch is platform-independent, every allowed platform is affected the same way.

Why: a client that distinguishes "this appliance has not activated any node yet, keep polling / finish activation" from other 404s (an appliance that does not exist at all, which this service words "Appliance not found: <id>") by matching the message text never recognises the no-agent condition. It sees a sentence AWS never sends, falls through to its generic not-found path, and typically abandons the activation retry loop instead of waiting for the first node to report its build.

Fix: the GetAgentDownload handler's no-agent-version branch and the AGENT_NOT_FOUND_MESSAGE constant / agent_not_found() helper it calls — render the fixed text "No compatible agent found for the specified appliance" with nothing interpolated. Status and code already match and must not change.

NOTE: this is NOT covered by open issue 20261217T051028Z-backup-external-error-messages-for-an-unknown-appliance.md, which carries only GetAppliance's "Appliance not found: <id>" and ListAppliances' "Invalid NextToken" wording, nor by 20261217T051028Z-backup-external-validationexception-messages-echo-rejected-values-anchor.md, which covers ValidationException rendering rather than this 404.

Traces: behavioral check backup-external.agent-download-rejects-unlisted-platform (assertion at check_backup_external_agent_download_rejects_unlisted_platform.py:162). Emulator source: services/service-com-amazonaws-backupexternal-backupexternal/src/ops/get_agent_download.rs:183-187 (the no-agent branch), :242-246 (agent_not_found), :255 (AGENT_NOT_FOUND_MESSAGE).

## Evidence
Behavioral suite replay against the booted emulator (22 checks, 2 passed, 14 mismatched, 6 errored — all backup-external).

[mismatch] backup-external.agent-download-rejects-unlisted-platform
  File "check_backup_external_agent_download_rejects_unlisted_platform.py", line 162, in run
    assert got == ("ResourceNotFoundException", _NO_AGENT)
  AssertionError: allowed platform WINDOWS on an appliance with no nodes was answered ('ResourceNotFoundException', 'Agent not found')

Expected (AWS, as recorded by the check's _NO_AGENT constant):
  HTTP 404, Error.Code = "ResourceNotFoundException"
  Error.Message = "No compatible agent found for the specified appliance"   <- entirely fixed text

Actual (emulator):
  HTTP 404, Error.Code = "ResourceNotFoundException"
  Error.Message = "Agent not found"

The appliance ARN and name used by the check are per-run values and are not part of the requirement; the message template itself has no variable part at all. The check asserts this for all five allowed AgentPlatform values (WINDOWS, LINUX_RPM, LINUX_SUSE_RPM, LINUX_DEB, LINUX_SCRIPT) and fails on the first, WINDOWS.

Emulator code producing it (services/service-com-amazonaws-backupexternal-backupexternal/src/ops/get_agent_download.rs):
  183  let Some(agent_version) = appliance.agent_version().map(str::to_string) else {
  185      return Err(GetAgentDownloadErrorModeled::ResourceNotFoundException(agent_not_found()).into());
  255  const AGENT_NOT_FOUND_MESSAGE: &str = "Agent not found";

## Steps to Reproduce
Boot the emulator and point a backup-external client (plus an iam client for the appliance role) at its data listener.

1. Create an IAM role trusted by backup-external.amazonaws.com with the backup-external:AppliancePlatform permission.
2. CreateAppliance with EnvironmentType=VMWARE, that role's ARN, NodeFaultTolerance=1 and a NetworkConfiguration, and do NOT activate any node, so the appliance stays PENDING with no reported agent version.
3. Call GetAgentDownload(ApplianceArn=<the new ARN>, Platform="WINDOWS") — or any of LINUX_RPM, LINUX_SUSE_RPM, LINUX_DEB, LINUX_SCRIPT.

Observed: HTTP 404, Error.Code "ResourceNotFoundException", Error.Message "Agent not found".
Expected: HTTP 404, Error.Code "ResourceNotFoundException", Error.Message "No compatible agent found for the specified appliance".

Equivalently: replay behavioral check backup-external.agent-download-rejects-unlisted-platform.
