Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__nova-act.export-without-caller-put-object-permission-rejected
Issue-Key: iam__nova-act.export-without-caller-put-object-permission-rejected|run#26|Timeout|time.sleep(min(2 ** attempt, 15))
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.novaact#AmazonNovaAgentsDataPlane
Issue-Commit: 9efc11dd27ae64b049d24029239f7e728b765944

# Nova Act: CreateWorkflowDefinition with an exportConfig never settles — the export-permission check exhausts its whole time budget

> _Note: this issue was identified against the code base at commit `9efc11dd27ae64b049d24029239f7e728b765944`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkflowDefinition

## Description
Cause 1 of 1 — CreateWorkflowDefinition carrying an exportConfig is never answered the way AWS answers it, and the check burns its entire 60 s budget without reaching a verdict.
AWS: recorded behavior only (documented at https://docs.aws.amazon.com/nova-act/latest/userguide/security-iam-service-with-iam.html). Nova Act validates the export bucket with the CALLER's own identity rather than a service role: a caller holding s3:PutObject on the bucket has CreateWorkflowDefinition(name, clientToken, exportConfig={s3BucketName, s3KeyPrefix}) accepted (status ACTIVE, an object written at the prefix), while an otherwise identical caller whose role grants only the nova-act actions is refused with ValidationException and the message "Failed to validate export bucket '<bucket>'. Ensure the bucket exists, is accessible, and is owned by the calling account (<account>)." — fixed text with the bucket name and the account id filled from the request and the caller. AWS answers both of these promptly; the recorded run completes well inside the check's budget.
Emulator: the replay ends with "Check timed out after 60.0s" — no verdict was reached. Hypothesis: the two call sites in the check retry only while the answer is AccessDeniedException/ValidationException (ten attempts with backoff up to 15 s), so a CreateWorkflowDefinition that the emulator keeps refusing — i.e. the caller-identity export validation above never resolving the way AWS resolves it, for the accepted caller, the refused caller, or both — consumes the whole budget in those sleeps. The model and the recording say nothing more than that AWS answers both callers promptly and distinctly.
Why: a client doing the ordinary thing — create a workflow definition with an export target under an assumed role — gets no usable answer at all within a normal request budget, so the operation is effectively unusable and nothing downstream of it (the export objects, the definition listing) can be exercised.
Fix: the CreateWorkflowDefinition handler and its export-config validation in the Nova Act service — resolve the caller's s3:PutObject permission on the named bucket against the signing principal's identity policies and answer at once: accept (status ACTIVE, write the prefix object) when it is held, and refuse ValidationException with the quoted sentence when it is not, instead of leaving the call in a state the caller must retry out of.
Traces: check iam__nova-act.export-without-caller-put-object-permission-rejected.

## Evidence
Expected (AWS): the caller holding s3:PutObject gets CreateWorkflowDefinition accepted (status "ACTIVE") and an object under its s3KeyPrefix; the caller holding only the nova-act actions gets ('ValidationException', "Failed to validate export bucket '<bucket>'. Ensure the bucket exists, is accessible, and is owned by the calling account (<account>).") — fixed text, with <bucket> from exportConfig.s3BucketName and <account> the calling account; the whole scenario completes inside the check's budget.
Actual (emulator): "Error: Check timed out after 60.0s" — no response verdict was reached. The check's only retry loops around CreateWorkflowDefinition retry on AccessDeniedException/ValidationException with backoff, so the budget is consumed by refusals of that operation rather than by any wait AWS also imposes.

## Steps to Reproduce
Replay iam__nova-act.export-without-caller-put-object-permission-rejected: create an S3 bucket; create two IAM roles trusting the account, one granted the four nova-act workflow-definition actions plus s3:PutObject on arn:aws:s3:::<bucket>/*, the other granted only the nova-act actions; assume each role; call nova-act CreateWorkflowDefinition(name, clientToken, exportConfig={s3BucketName: <bucket>, s3KeyPrefix: <prefix>}) as each caller and observe that neither call is answered as AWS answers it within the 60 s budget.
