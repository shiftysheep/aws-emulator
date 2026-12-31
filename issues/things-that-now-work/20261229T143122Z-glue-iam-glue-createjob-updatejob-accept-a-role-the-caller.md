Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__iam.create-job-without-pass-role-on-its-role-denied-until-granted glue__iam.create-job-with-pass-role-conditioned-on-another-service-denied glue__iam.update-job-to-a-role-without-pass-role-denied-and-keeps-its-role
Issue-Key: glue__iam.create-job-without-pass-role-on-its-role-denied-until-granted|_refusal#26|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {answer!r}")
Issue-Key: glue__iam.create-job-with-pass-role-conditioned-on-another-service-denied|_refusal#22|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {answer!r}")
Issue-Key: glue__iam.update-job-to-a-role-without-pass-role-denied-and-keeps-its-role|_refusal#29|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# Glue CreateJob/UpdateJob accept a Role the caller holds no iam:PassRole for

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateJob, UpdateJob

## Description
Cause 1 of 1: Glue job creation and update do not require iam:PassRole on the job's Role, and do not honour a PassRole grant conditioned on iam:PassedToService.

AWS: recorded behavior only — PassRole is not expressed in the Smithy model. Creating or updating a Glue job with a Role requires iam:PassRole on that role for the caller (https://docs.aws.amazon.com/glue/latest/dg/using-identity-based-policies.html), and a PassRole grant conditioned on iam:PassedToService naming another service does not satisfy it. A request without it is refused with AccessDeniedException whose message names the caller ARN, iam:PassRole and the role ARN from the request; the job is not created and an UpdateJob leaves the job on its previous role.

Emulator: all three calls answer 200 — CreateJob returns the job Name, UpdateJob returns the JobName — so the role is attached with no PassRole evaluation at all. (The open issue 20261216T225108Z-glue-iam-glue-ignores-iam-authorization-including-iam-passrole-and records this class for other Glue operations; these three checks are not carried by it.)

Why: any caller that can reach Glue can run jobs as any role in the account, including roles far more privileged than itself — the escalation PassRole exists to prevent.

Fix: the CreateJob and UpdateJob handlers' authorization step, before the job is written to state.

Traces: glue__iam.create-job-without-pass-role-on-its-role-denied-until-granted, glue__iam.create-job-with-pass-role-conditioned-on-another-service-denied, glue__iam.update-job-to-a-role-without-pass-role-denied-and-keeps-its-role.

## Evidence
"the request was expected to be refused but returned {'Name': '<job>'}" (CreateJob, no PassRole); the same for a PassRole grant conditioned on another service; "the request was expected to be refused but returned {'JobName': '<job>'}" (UpdateJob).

## Steps to Reproduce
1. Create a role trusting glue.amazonaws.com.
2. As a principal with glue:CreateJob/glue:UpdateJob but no iam:PassRole on that role (or with PassRole conditioned on iam:PassedToService = some other service), call CreateJob and UpdateJob naming it.
3. Both are accepted.
