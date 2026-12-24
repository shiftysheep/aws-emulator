Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone__iam__sts.project-create-denied-by-role-policy-then-creator-listed-as-owner-rejected
Issue-Key: datazone__iam__sts.project-create-denied-by-role-policy-then-creator-listed-as-owner-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {sorted(result)!r}")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.datazone#DataZone com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# datazone CreateProject is not authorized: a session whose role policy denies it still creates the project

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
Cause 1 of 1 — CreateProject performs no identity-policy authorization.
AWS: DataZone authorizes datazone:CreateProject against the caller's identity policy; a role session whose policy does not allow it (or explicitly denies it) is refused with AccessDeniedException and no project is created, so the creator is never listed as its owner. Recorded behavior only (authorization is not expressed in the Smithy model).
Emulator: the call answers 200 with a full project body (keys createdAt, createdBy, domainId, id, lastUpdatedAt, name, projectStatus, resourceTags) and the creator is registered as owner.
Why: a client cannot verify that DataZone enforces its own IAM actions; a denied principal both mutates the domain and acquires project ownership, so every least-privilege test of DataZone passes vacuously.
Fix: datazone's CreateProject handler — identity-policy authorization before the project is created (and before the creator is added as owner).
Traces: datazone__iam__sts.project-create-denied-by-role-policy-then-creator-listed-as-owner-rejected

## Evidence
AssertionError: expected the call to be refused, but it succeeded: ['ResponseMetadata', 'createdAt', 'createdBy', 'domainId', 'id', 'lastUpdatedAt', 'name', 'projectStatus', 'resourceTags'] — the session's role policy did not allow datazone:CreateProject.

## Steps to Reproduce
1. Create a DataZone domain. 2. Create a role whose inline policy omits (or explicitly denies) datazone:CreateProject and AssumeRole into it. 3. Call CreateProject as that session — observe HTTP 200 and a created project instead of AccessDeniedException.
