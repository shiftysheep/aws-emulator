Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__iam.submit-job-policy-naming-definition-without-revision-denied batch__iam.submit-job-policy-naming-one-revision-denies-another-rejected batch__iam.submit-job-revision-wildcard-policy-allows-every-revision
Issue-Key: batch__iam.submit-job-policy-naming-definition-without-revision-denied|run#22|AssertionError|assert got == ("AccessDeniedException", expected), f"a grant without a revision must not match; got {got!r}"
Issue-Key: batch__iam.submit-job-policy-naming-one-revision-denies-another-rejected|run#22|AssertionError|assert got == ("AccessDeniedException", expected), f"a revision the grant does not name must be denied; got {got!r}"
Issue-Key: batch__iam.submit-job-revision-wildcard-policy-allows-every-revision|run#24|AssertionError|assert got == ("AccessDeniedException", expected), (
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 95575a83040054b9aaf991f1bdac476cfbb5d186

# batch__iam: SubmitJob is not authorized against the job-definition resource ARN — a grant that does not cover the submitted definition/revision admits the job instead of denying it

> _Note: this issue was identified against the code base at commit `95575a83040054b9aaf991f1bdac476cfbb5d186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: Batch SubmitJob performs no identity-based policy evaluation on the job-definition resource it is given, so a caller whose grant names a different definition, or the definition without a revision, is admitted.

AWS: batch:SubmitJob is authorized against the fully-qualified job-definition ARN `arn:<partition>:batch:<region>:<account>:job-definition/<name>:<revision>` that the request resolves to (plus the job-queue ARN). A grant listing `job-definition/<name>` with NO revision suffix matches no submission, because the request always names `<name>:<revision>`; a grant listing `job-definition/<name>:*` matches every revision of that name only; a grant on one revision does not match another, and a grant on one name does not match a longer name that merely has it as a prefix. A submission the policy does not cover is refused HTTP 400 `AccessDeniedException` with the message `User: <caller ARN> is not authorized to perform: batch:SubmitJob on resource: <job definition ARN> because no identity-based policy allows the batch:SubmitJob action` — fixed text with the caller's assumed-role session ARN (`arn:<partition>:sts::<account>:assumed-role/<role>/<session>`), the action name and the job-definition ARN from the request as its variable parts — and no job is created (ListJobs for the submitted job name stays empty). Recorded behavior for the exact sentence; the Smithy model exposes only ClientException/ServerException on SubmitJob, AccessDeniedException being the authorization layer's. Reference: https://docs.aws.amazon.com/batch/latest/userguide/iam-example-restrict-job-submission.html
Emulator: every one of these submissions is served HTTP 200 with a jobId — the call returns `('ok', '<job id>')` where an AccessDeniedException was required. All three arms (bare-name grant, one-revision-grants-another, name-prefix outside a `<name>:*` grant) are admitted, so resource-level authorization for batch:SubmitJob is simply not applied; the granted control submissions succeed for the same reason rather than because the policy allows them.
Why: the documented way to restrict who may submit which job definition has no effect in the emulator. A client validating its least-privilege policy sees every scoped grant behave as `Resource: "*"`, so a policy that AWS would reject the submission under appears to work, and jobs that production IAM would block are created here.
Fix: SubmitJob's authorization step — the resource ARN it composes for the resolved job definition and the identity-policy evaluation (including revision-suffix and prefix matching) that must precede job creation, plus the AccessDeniedException it raises.
Traces: batch__iam.submit-job-policy-naming-definition-without-revision-denied, batch__iam.submit-job-policy-naming-one-revision-denies-another-rejected, batch__iam.submit-job-revision-wildcard-policy-allows-every-revision

## Evidence
All three checks fail at the same assertion shape:
- submit-job-policy-naming-definition-without-revision-denied: AssertionError: a grant without a revision must not match; got ('ok', '38e77023-8fc4-408a-8604-32cc7ee11efa') — expected ('AccessDeniedException', 'User: arn:aws:sts::<account>:assumed-role/<role>/jd-bare-name is not authorized to perform: batch:SubmitJob on resource: <job definition ARN> because no identity-based policy allows the batch:SubmitJob action'). Grant was Resource [job-definition/<name> (no revision), job-definition/<control>:*, <queue ARN>].
- submit-job-policy-naming-one-revision-denies-another-rejected: AssertionError: a revision the grant does not name must be denied; got ('ok', '7614db12-cc0f-4139-826d-fc8f89f159c9').
- submit-job-revision-wildcard-policy-allows-every-revision: AssertionError: a definition outside the granted name must be denied; got ('ok', '578950b2-7cb6-46a6-91f7-e1f3da487c16'). Grant was Resource [job-definition/<name>:*, <queue ARN>]; the submission named a longer definition name.
(The job ids quoted are this run's values; the requirement is the AccessDeniedException, not the id.)

## Steps to Reproduce
Replay the checks in trace_ids. Create an unmanaged compute environment and a queue, register two job definitions, create a role trusted by the account root whose inline policy allows batch:SubmitJob only on specific job-definition ARNs plus the queue ARN, AssumeRole it, and SubmitJob with those credentials naming (a) `<name>:<revision>` where the grant lists `<name>` with no revision, (b) a revision the grant does not name, (c) a definition name outside the granted `<name>:*`. Each must answer AccessDeniedException and leave no job in ListJobs for that job name.
