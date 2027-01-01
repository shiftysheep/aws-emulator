Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.describe-execution-kms-access-denied stepfunctions.send-task-failure-kms-access-denied
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.describe-execution-kms-access-denied|run#17|AssertionError|assert refused == expected, f"expected {expected!r}, got {refused!r}"
Issue-Key: stepfunctions.send-task-failure-kms-access-denied|run#18|AssertionError|assert stable == expected, f"expected message {expected!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 6c9521781232f28079b980c7bde537ec0dc8bc3b

# stepfunctions: the relayed KMS explicit-deny message in KmsAccessDeniedException ends with a period AWS does not emit (DescribeExecution, SendTaskFailure)

> _Note: this issue was identified against the code base at commit `6c9521781232f28079b980c7bde537ec0dc8bc3b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeExecution

## Description
One cause.

Cause 1 of 1: every Step Functions refusal that relays the KMS authorization layer's explicit-deny verdict for a state machine's customer-managed key renders the KMS sentence with a trailing '.' before the SDK's service framing. Failing checks: stepfunctions.describe-execution-kms-access-denied, stepfunctions.send-task-failure-kms-access-denied.

AWS: recorded behavior only for the wording — the text is the KMS authorization layer's verdict, which Step Functions wraps into its own refusal and suffixes with the SDK service framing. The error classification itself IS modeled: Smithy (services/service-com-amazonaws-sfn-awsstepfunctions/smithy-model/com-amazonaws-sfn-awsstepfunctions.json) binds both DescribeExecution and SendTaskFailure to KmsAccessDeniedException (errorKind client, httpError 400), alongside KmsInvalidStateException and KmsThrottlingException; the underlying kms:Decrypt call's own model (services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json) does not model AccessDeniedException at all, so the message text comes from the recording. The recorded AWS message is the KMS sentence followed, with ONE space, by the framing:

    User: <caller-arn> is not authorized to perform: <action> on resource: <key-arn> with an explicit deny in a <policy-kind> policy (Service: Kms, Status Code: 400, Request ID: <request-id>) (SDK Attempt Count: <n>)

Fixed text: 'User: ', ' is not authorized to perform: ', ' on resource: ', ' with an explicit deny in a ', ' policy', then ' (Service: Kms, Status Code: 400, Request ID: ' and ') (SDK Attempt Count: '. The KMS sentence ENDS at 'policy' — no '.' separates it from the '(Service: Kms, ...)' framing. Variable parts come from the request and state: <caller-arn> is the calling principal (an IAM user ARN for a direct DescribeExecution caller, the assumed-role session ARN of the execution role for the activity/SendTaskFailure path), <action> is the refused IAM action (kms:Decrypt here), <key-arn> is the CMK named in the state machine's encryptionConfiguration.kmsKeyId, <policy-kind> is 'resource-based' for a key-policy Deny ('identity-based' for an identity-policy Deny), and <request-id>/<n> are per-run values the checks normalise away. The specific key ids, role names, session ids and request ids in the replay output are one run's values filling this template, not part of it.

Emulator: for both checks the HTTP status (400), the error code (KmsAccessDeniedException), the refused action, the key ARN, the caller ARN and the policy-kind attribution are all correct. Only the message diverges: a '.' is appended to the KMS sentence, so it reads '... with an explicit deny in a resource-based policy. (Service: Kms, Status Code: 400, Request ID: ...) (SDK Attempt Count: ...)' instead of ending at 'policy' before the framing.

Why: an explicit Deny and a plain missing permission surface under the same error code, so a client attributes the denial only by matching the clause immediately before the '(Service: Kms, ...)' framing. Callers that parse the KmsAccessDeniedException message from DescribeExecution or SendTaskFailure — to decide between failing on a key-policy misconfiguration and retrying a transient denial — match ' with an explicit deny in a resource-based policy' followed directly by ' (Service: Kms'; the intervening '.' breaks that match and the refusal is misclassified.

Fix: the shared KMS authorization-denial message formatter behind the Step Functions KMS refusal path — the component that renders the explicit-deny text relayed verbatim into KmsAccessDeniedException by the DescribeExecution and SendTaskFailure handlers — must not terminate the sentence with a period. One formatter serves all the relayed variants, so they change together. NOTE: open issue 20261231T000535Z-kms-stepfunctions-the-kms-explicit-deny-message-carried.md records the same formatter defect but is filed under service kms__stepfunctions and carries only that service's six replay keys; the suite reports these two stepfunctions checks as unowned, so they need their own work item to be re-replayed.

Traces: stepfunctions.describe-execution-kms-access-denied (DescribeExecution on an execution of a CMK-encrypted state machine after a key-policy Deny on kms:Decrypt for the caller) and stepfunctions.send-task-failure-kms-access-denied (SendTaskFailure with the activity task token after the same Deny against the execution role's session).

## Evidence
Both checks fail as 'mismatch' on the same single-character difference.

stepfunctions.describe-execution-kms-access-denied (check_stepfunctions_describe_execution_kms_access_denied.py line 303, `assert refused == expected`):
  expected ('KmsAccessDeniedException', 400, 'User: <iam-user-arn> is not authorized to perform: kms:Decrypt on resource: <key-arn> with an explicit deny in a resource-based policy (Service: Kms, Status Code: 400, Request ID: <request-id>) (SDK Attempt Count: <n>)')
  got      ('KmsAccessDeniedException', 400, 'User: <iam-user-arn> is not authorized to perform: kms:Decrypt on resource: <key-arn> with an explicit deny in a resource-based policy. (Service: Kms, Status Code: 400, Request ID: <request-id>) (SDK Attempt Count: <n>)')
The code and status match; the request id and attempt count are normalised on both sides, isolating the trailing '.' after 'resource-based policy' as the entire divergence.

stepfunctions.send-task-failure-kms-access-denied (check_stepfunctions_send_task_failure_kms_access_denied.py line 251, `assert stable == expected`):
  expected message 'User: arn:aws:sts::<account>:assumed-role/<execution-role>/<session> is not authorized to perform: kms:Decrypt on resource: <key-arn> with an explicit deny in a resource-based policy (Service: Kms, Status Code: 400, Request ID: <request-id>) (SDK Attempt Count: <n>)'
  got      '... with an explicit deny in a resource-based policy. (Service: Kms, Status Code: 400, Request ID: ...) (SDK Attempt Count: 1)'
The check normalises the session id, request id and attempt count before comparing, so again only the '.' differs. (The role name, session id, key id and request id printed in the replay output are that run's values filling the template.)

## Steps to Reproduce
1. kms:CreateKey a SYMMETRIC_DEFAULT / ENCRYPT_DECRYPT CMK; create an IAM role trusted by states.amazonaws.com and grant it kms:Decrypt and kms:GenerateDataKey on the key.
2. states:CreateStateMachine (STANDARD) with encryptionConfiguration {type: CUSTOMER_MANAGED_KMS_KEY, kmsKeyId: <the CMK>} and that execution role; for the SendTaskFailure case the definition has a Task state on an activity ARN created with CreateActivity.
3. StartExecution, and for the activity case GetActivityTask to obtain a task token.
4. kms:PutKeyPolicy on the CMK with the default statement plus Effect Deny, Principal {"AWS": <the calling principal / execution-role ARN>}, Action ['kms:Decrypt','kms:GenerateDataKey*'], Resource '*'.
5. Call states:DescribeExecution on the execution ARN, and states:SendTaskFailure with the task token. Each is refused with KmsAccessDeniedException / HTTP 400 (correct).
6. Compare the Error.Message to AWS's text. Observed: the KMS sentence ends '...with an explicit deny in a resource-based policy.' and is then followed by ' (Service: Kms, Status Code: 400, Request ID: ...) (SDK Attempt Count: ...)'; AWS ends the sentence at '...policy' with no period before the framing.
