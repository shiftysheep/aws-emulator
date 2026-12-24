Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__kms.automated-reasoning-policy-cmk-without-caller-kms-permission-rejected bedrock__kms.automated-reasoning-policy-key-pending-deletion-rejected bedrock__kms.guardrail-key-denying-bedrock-grants-rejected bedrock__kms.knowledge-base-evaluation-job-cmk-caller-without-key-grant-rejected
Issue-Key: bedrock__kms.automated-reasoning-policy-cmk-without-caller-kms-permission-rejected|run#21|AssertionError|assert got == (
Issue-Key: bedrock__kms.automated-reasoning-policy-key-pending-deletion-rejected|run#16|AssertionError|assert got == (
Issue-Key: bedrock__kms.guardrail-key-denying-bedrock-grants-rejected|run#27|AssertionError|assert len(grants) > len([g for g in grants if g.get("Constraints")]), (
Issue-Key: bedrock__kms.knowledge-base-evaluation-job-cmk-caller-without-key-grant-rejected|run#57|AssertionError|raise AssertionError(f"evaluation job still {status!r} after its stop")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.kms#TrentService
Issue-Commit: f1a60bc95e5651fb52e743146e3737e1383d6cf3

# bedrock__kms: 4 net-new causes — the two CMK refusals on CreateAutomatedReasoningPolicy are emulator-worded, CreateGuardrail omits Bedrock's unconstrained key grant, and a stopped evaluation job never leaves Stopping

> _Note: this issue was identified against the code base at commit `f1a60bc95e5651fb52e743146e3737e1383d6cf3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAutomatedReasoningPolicy, CreateGuardrail, StopEvaluationJob

## Description
Four distinct root causes in the Bedrock control plane's handling of customer managed KMS keys, all grounded in failing behavioral checks under the suite's `bedrock__kms` heading. They are independent and each must be closed before this issue is submitted.

Related open issues that do NOT cover these: `20261216T195316Z-bedrock-automated-reasoning-policies-build-workflow-validation-progression.md` (build-workflow validation/progression, not the KMS refusal wording), `20261219T201824Z-bedrock-the-end-to-end-evaluation-job-lifecycle--r2.md` (the job never reaching Completed from InProgress — Cause 4 below is the distinct Stopping→Stopped transition after an explicit StopEvaluationJob), and `20261223T164617Z-bedrock-error-responses-diverge-in-constraint-order-message.md` (generic constraint/ordering wording, not these two KMS-specific templates).

--- Cause 1 of 4: CreateAutomatedReasoningPolicy's "caller may not use the key" refusal uses the wrong message text ---
Failing check: bedrock__kms.automated-reasoning-policy-cmk-without-caller-kms-permission-rejected

AWS: Smithy — CreateAutomatedReasoningPolicy (POST /automated-reasoning-policies) models `kmsKeyId` (KmsKeyId, @length 1..2048) and the error `AccessDeniedException` with @httpError 403. Bedrock evaluates the policy's customer key with the *caller's* own KMS permissions, so a caller allowed bedrock:CreateAutomatedReasoningPolicy but not kms:GenerateDataKey/Decrypt/DescribeKey on the named key is refused. Recorded behavior: 403 AccessDeniedException with the message "The role you provided doesn't have permissions to access the KMS key you provided. Check your permissions and try again." That message is entirely fixed text for this error class — it has no variable parts; the key and role are deliberately not interpolated.

Emulator: answers AccessDeniedException with the message "You don't have sufficient permissions for this KMS key." — a different, emulator-authored sentence. The error code is correct; only the message diverges.

Why: a client that matches on, logs, or surfaces AWS's refusal text for a KMS-permission failure sees a sentence AWS never emits. Operators cannot tell a role-permission failure from any other key refusal, and the remediation hint AWS gives ("Check your permissions and try again") is lost.

Fix: the CreateAutomatedReasoningPolicy handler's KMS-authorization branch (the error construction for the caller-key-permission denial), not KMS itself.

--- Cause 2 of 4: CreateAutomatedReasoningPolicy leaks KMS's own pending-deletion wording instead of Bedrock's key-state message ---
Failing check: bedrock__kms.automated-reasoning-policy-key-pending-deletion-rejected

AWS: Smithy — CreateAutomatedReasoningPolicy models `ValidationException` with @httpError 400. When the named `kmsKeyId` is a key whose KeyState is PendingDeletion (and symmetrically any state Bedrock cannot use), Bedrock refuses with 400 ValidationException and the message "The state of the KMS key you provided isn't compatible with the operation. Check the state and try again." This message is entirely fixed text for the error class: it names neither the key nor the state. Once CancelKeyDeletion + EnableKey restore the key, the identical request is accepted and GetAutomatedReasoningPolicy reports that key in `kmsKeyArn`.

Emulator: answers 400 ValidationException whose message is KMS's own internal phrasing, "<key-arn> is pending deletion." — e.g. "arn:aws:kms:us-west-2:000000000000:key/97326a18-... is pending deletion." (the ARN is a per-run value; the defect is the template, which interpolates a key ARN where AWS interpolates nothing). The emulator is surfacing the KMS crate's DescribeKey/GenerateDataKey error string verbatim rather than mapping the key-state failure onto Bedrock's own message.

Why: the response code is right but the text belongs to another service. Clients that distinguish Bedrock's key-state class from its key-permission class by message get neither, and the key ARN is exposed in an error where AWS deliberately does not echo it.

Fix: the CreateAutomatedReasoningPolicy handler's key-state precondition — map the KMS key-state failure to Bedrock's ValidationException message rather than propagating the KMS error string.

--- Cause 3 of 4: CreateGuardrail under a customer managed key creates only guardrail-scoped grants, omitting Bedrock's own unconstrained grant ---
Failing check: bedrock__kms.guardrail-key-denying-bedrock-grants-rejected

AWS: Smithy — CreateGuardrail (POST /guardrails, @http code 202) models `kmsKeyId`. Per AWS's guardrails KMS documentation, when a guardrail is created under a customer managed key Bedrock creates grants on that key to the service principal `bedrock.<region>.amazonaws.com`: at least one grant **constrained** by EncryptionContextSubset `aws:bedrock:guardrail-id` = the new guardrail's id, **and** at least one further grant for Bedrock itself that carries **no** Constraints. ListGrants on the key therefore reports strictly more grants than the subset that carries Constraints, and every grant is retired when DeleteGuardrail completes.

Emulator: the grantee principal and the guardrail-id constraint are correct, but every grant the emulator creates carries Constraints — ListGrants reports no unconstrained grant at all. Replay fails on "every grant is constrained to the guardrail; expected one unconstrained grant for Bedrock itself".

Why: the key's grant set misrepresents what Bedrock actually holds on the key. A client auditing grants (or a test asserting least-privilege on a guardrail key) sees a grant topology AWS never produces, and anything depending on Bedrock's service-level, context-free access to the key (operations outside a single guardrail's encryption context) would be denied against real AWS while appearing fine here.

Fix: the CreateGuardrail handler's KMS grant provisioning (the state transition that mints the grants on the customer key), and the matching retirement path in DeleteGuardrail.

--- Cause 4 of 4: StopEvaluationJob leaves the job in Stopping forever; it never reaches the terminal Stopped ---
Failing check: bedrock__kms.knowledge-base-evaluation-job-cmk-caller-without-key-grant-rejected

AWS: Smithy — StopEvaluationJob (POST /evaluation-job/{jobIdentifier}/stop) returns 200 with an empty body; GetEvaluationJob's required `status` is the enum EvaluationJobStatus with values InProgress | Completed | Failed | Stopping | Stopped | Deleting. Stopping is a transient state: after an accepted StopEvaluationJob the job moves Stopping → Stopped, a terminal value, and GetEvaluationJob then reports status "Stopped".

Emulator: StopEvaluationJob is accepted and GetEvaluationJob reports "Stopping", and the job stays "Stopping" indefinitely — the check polls GetEvaluationJob to its whole remaining budget and never observes any of Completed/Failed/Stopped, failing with "evaluation job still 'Stopping' after its stop". The Stopping→Stopped transition is simply not implemented, so the state machine has a sink state.

Why: the evaluation-job lifecycle never terminates. A client (or teardown path) that waits for a terminal status after stopping a job hangs forever, and resources the job holds (the customer key, the output bucket, the knowledge base) are never observably released. This is distinct from the already-open InProgress→Completed gap: here an explicit stop was accepted and acknowledged with the transient status, then abandoned.

Fix: the evaluation-job state machine — the StopEvaluationJob handler / the job state that owns status progression must settle Stopping to Stopped.

Traces: see trace_ids; all four causes are examples drawn from the suite's `bedrock__kms` checks listed there.

## Evidence
Cause 1 — bedrock__kms.automated-reasoning-policy-cmk-without-caller-kms-permission-rejected
  Expected (AWS): ("AccessDeniedException", "The role you provided doesn't have permissions to access the KMS key you provided. Check your permissions and try again.")  [HTTP 403]
  Actual (emulator): ("AccessDeniedException", "You don't have sufficient permissions for this KMS key.")
  Replay: AssertionError: refusal was ('AccessDeniedException', "You don't have sufficient permissions for this KMS key.")

Cause 2 — bedrock__kms.automated-reasoning-policy-key-pending-deletion-rejected
  Expected (AWS): ("ValidationException", "The state of the KMS key you provided isn't compatible with the operation. Check the state and try again.")  [HTTP 400, no value interpolated]
  Actual (emulator): ("ValidationException", "<key-arn> is pending deletion.") — KMS's own wording with the key ARN interpolated
  Replay: AssertionError: the request naming the retiring key was refused with ('ValidationException', 'arn:aws:kms:...:key/<uuid> is pending deletion.')

Cause 3 — bedrock__kms.guardrail-key-denying-bedrock-grants-rejected
  Expected (AWS): ListGrants on the guardrail's CMK reports grants to bedrock.<region>.amazonaws.com of which at least one carries NO Constraints, i.e. len(grants) > len([g for g in grants if g.get("Constraints")])
  Actual (emulator): every grant carries Constraints (EncryptionContextSubset aws:bedrock:guardrail-id); there is no unconstrained grant
  Replay: AssertionError: every grant is constrained to the guardrail; expected one unconstrained grant for Bedrock itself
  (The earlier assertions in the same check — the grant-denying key is refused with AccessDeniedException, no stray grants are left, the grantee is the regional Bedrock service principal, the constraint names the new guardrail — all passed.)

Cause 4 — bedrock__kms.knowledge-base-evaluation-job-cmk-caller-without-key-grant-rejected
  Expected (AWS): after StopEvaluationJob, GetEvaluationJob.status converges to a terminal EvaluationJobStatus and specifically to "Stopped"
  Actual (emulator): GetEvaluationJob.status is "Stopping" on every poll for the whole remaining budget; no terminal value is ever reached
  Replay: AssertionError: evaluation job still 'Stopping' after its stop

## Steps to Reproduce
Cause 1: create a symmetric customer managed KMS key. Create an IAM role trusted by the account root and grant it only bedrock:CreateAutomatedReasoningPolicy/GetAutomatedReasoningPolicy/DeleteAutomatedReasoningPolicy/TagResource (no kms:* on the key); assume it. As that role, call CreateAutomatedReasoningPolicy with a valid policyDefinition and kmsKeyId=<key arn>. Observe the error code and message. (Control: the same role creating a policy with no kmsKeyId succeeds; after adding kms:GenerateDataKey/Decrypt/DescribeKey on the key, the identical request is admitted and GetAutomatedReasoningPolicy reports kmsKeyArn = the key.)

Cause 2: create two symmetric CMKs. Create a policy under the first (control). ScheduleKeyDeletion(PendingWindowInDays=7) on the second and confirm DescribeKey reports KeyState PendingDeletion. Call CreateAutomatedReasoningPolicy with kmsKeyId=<second key arn>; observe the ValidationException message. Then CancelKeyDeletion + EnableKey and re-issue the identical request — it should be admitted and report that key.

Cause 3: create a symmetric CMK whose key policy allows the account root kms:* and DENIES kms:CreateGrant when kms:ViaService matches bedrock.*.amazonaws.com. CreateGuardrail with kmsKeyId=<key arn> — it is correctly refused and leaves no grants. PutKeyPolicy removing the deny, then re-issue CreateGuardrail. Call ListGrants on the key: AWS reports a guardrail-id-constrained grant AND an unconstrained grant to bedrock.<region>.amazonaws.com; the emulator reports only constrained grants.

Cause 4: create a CMK whose policy lets bedrock.amazonaws.com GenerateDataKey/Decrypt/DescribeKey for evaluation-job ARNs, an output bucket, and a knowledge base. CreateEvaluationJob (applicationType RagEvaluation) with customerEncryptionKeyId=<key arn> and wait for it to be admitted. Call StopEvaluationJob(jobIdentifier=<job arn>), then poll GetEvaluationJob: the status stays "Stopping" and never becomes "Stopped".
