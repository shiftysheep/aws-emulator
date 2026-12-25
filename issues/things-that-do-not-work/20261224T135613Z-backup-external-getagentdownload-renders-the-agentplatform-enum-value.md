Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup-external.agent-download-rejects-unlisted-platform
Issue-Shape-Id: com.amazonaws.backupexternal#BackupExternal
Issue-Key: backup-external.agent-download-rejects-unlisted-platform|run#5|AssertionError|assert got == ("ValidationException", _BAD_PLATFORM), (
Issue-Finder-Service: com.amazonaws.backupexternal#BackupExternal
Issue-Trace-Services: com.amazonaws.backupexternal#BackupExternal
Issue-Commit: a797f995f9c4d913f538f9ccc38e91d51b428ad6

# backup-external GetAgentDownload renders the AgentPlatform enum value set in the wrong order in its ValidationException message

> _Note: this issue was identified against the code base at commit `a797f995f9c4d913f538f9ccc38e91d51b428ad6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAgentDownload

## Description
ONE net-new root cause in how backup-external renders the bracketed enum value set of a constraint-violation ValidationException for GetAgentDownload's Platform member. The HTTP status (400) and the error code (ValidationException) are correct, and the fixed text of the message is correct; only the ORDER of the values inside the bracketed set diverges, so a client matching on AWS's refusal text never matches.

Cause 1 of 1: the AgentPlatform value set is emitted with LINUX_DEB before LINUX_SCRIPT, where AWS emits LINUX_SCRIPT before LINUX_DEB. Failing check: backup-external.agent-download-rejects-unlisted-platform.

AWS: Smithy GetAgentDownload.Platform is required, bound as httpQuery 'platform', and targets the enum AgentPlatform; the operation's modeled errors include ValidationException (httpError 400). A value outside the enum is refused 400/ValidationException with the message "1 validation error detected: Value at 'platform' failed to satisfy constraint: Member must satisfy enum value set: [WINDOWS, LINUX_RPM, LINUX_SUSE_RPM, LINUX_SCRIPT, LINUX_DEB]". Fixed text: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy enum value set: [", "]". Variable parts: the member name as the wire spells it (lowerCamel 'platform') and the comma-separated enum value list; the rejected value itself is NOT part of the template and correctly does not appear. The AgentPlatform value ORDER AWS emits for this member is WINDOWS, LINUX_RPM, LINUX_SUSE_RPM, LINUX_SCRIPT, LINUX_DEB (recorded behavior; note the repo's on-disk model lists AgentPlatform as WINDOWS, LINUX_RPM, LINUX_SUSE_RPM, LINUX_DEB, LINUX_SCRIPT, i.e. the last two transposed relative to what the service emits, so taking declaration order from this model reproduces the defect).

Emulator: answers 400/ValidationException with "1 validation error detected: Value at 'platform' failed to satisfy constraint: Member must satisfy enum value set: [WINDOWS, LINUX_RPM, LINUX_SUSE_RPM, LINUX_DEB, LINUX_SCRIPT]" — LINUX_DEB and LINUX_SCRIPT swapped. Everything else in the response matches.

Why: a client or test that asserts on the documented refusal text for an unsupported agent platform (including the case-sensitivity probe 'linux_rpm') cannot match the emulator's message, and a client that parses the bracketed set to present the installer platforms a user may pick lists them in an order AWS never emits.

Fix: the shared constraint-violation message renderer for this service (the enum branch of the centralized deserialize->validate step mounted via smithy_macros::smithy_model! for the backup-external crate) must emit AgentPlatform's values in the order the service publishes them rather than the order this member's enum happens to be listed in on disk.

Related but NOT covering this: open issue 20261217T051028Z-backup-external-validationexception-messages-echo-rejected-values-anchor.md reports enum sets rendered ALPHABETICALLY SORTED plus a rejected-value echo on other members (diskType, resourceTargetType). Neither fault is present here — this message echoes no value and is not alphabetically sorted; it is specifically AgentPlatform's declaration order being wrong, so closing that issue by 'preserve declaration order' leaves this check still failing.

Traces: behavioral check backup-external.agent-download-rejects-unlisted-platform.

## Evidence
Behavioral suite replay against the booted emulator, check backup-external.agent-download-rejects-unlisted-platform (18/22 passed overall; this check [mismatch]).

The check creates an appliance with no nodes, confirms every allowed platform (WINDOWS, LINUX_RPM, LINUX_SUSE_RPM, LINUX_DEB, LINUX_SCRIPT) is answered ResourceNotFoundException "No compatible agent found for the specified appliance" (this part passes), then calls GetAgentDownload with Platform='MACOS'.

  expected (code, message) = ('ValidationException', "1 validation error detected: Value at 'platform' failed to satisfy constraint: Member must satisfy enum value set: [WINDOWS, LINUX_RPM, LINUX_SUSE_RPM, LINUX_SCRIPT, LINUX_DEB]")
  actual   (code, message) = ('ValidationException', "1 validation error detected: Value at 'platform' failed to satisfy constraint: Member must satisfy enum value set: [WINDOWS, LINUX_RPM, LINUX_SUSE_RPM, LINUX_DEB, LINUX_SCRIPT]")

AssertionError: platform MACOS was answered ('ValidationException', "1 validation error detected: Value at 'platform' failed to satisfy constraint: Member must satisfy enum value set: [WINDOWS, LINUX_RPM, LINUX_SUSE_RPM, LINUX_DEB, LINUX_SCRIPT]")

The only differing bytes are the final two members of the bracketed set. The same message is required for the case-sensitivity probe Platform='linux_rpm', which the check asserts next. 'MACOS'/'linux_rpm' are the check's fill-ins for 'any value outside the enum' and are deliberately absent from the message in both AWS and the emulator; the requirement is the value list and its order.

## Steps to Reproduce
1. Boot the emulator and point a backup-external client at its data listener.
2. Create an IAM role assumable by backup-external.amazonaws.com with the backup-external:AppliancePlatform permission, then CreateAppliance (EnvironmentType=VMWARE, NodeFaultTolerance=1, a valid NetworkConfiguration) and keep the returned ApplianceArn. The appliance has no nodes.
3. Call GetAgentDownload(ApplianceArn=<that arn>, Platform='MACOS') — i.e. GET /appliances/appliance/{ApplianceArn}/agent?platform=MACOS.
4. Observe 400 / ValidationException (both correct) and read $.message: the bracketed enum value set ends "..., LINUX_DEB, LINUX_SCRIPT]" where AWS ends "..., LINUX_SCRIPT, LINUX_DEB]".
5. Repeat with Platform='linux_rpm' (wrong case) for the same message.
6. Re-replay behavioral check backup-external.agent-download-rejects-unlisted-platform to confirm the fix.
