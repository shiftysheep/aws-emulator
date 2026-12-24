Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__kms.delete-payment-connector-succeeds-while-key-denies-execution-role
Issue-Key: bedrock-agentcore-control__kms.delete-payment-connector-succeeds-while-key-denies-execution-role|run#32|Timeout|time.sleep(min(2 ** attempt, 8))
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.kms#TrentService
Issue-Commit: 5e0c7ea2df5dd222a7072df21323cf9947289dd5

# bedrock-agentcore-control__kms: ListPaymentConnectors serves a connector's key-encrypted fields in clear while the manager's key denies the execution role Decrypt (masking never applied, so the delete-under-denied-key path is never reached)

> _Note: this issue was identified against the code base at commit `5e0c7ea2df5dd222a7072df21323cf9947289dd5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPaymentConnectors

## Description
Cause 1 of 1: ListPaymentConnectors never masks the members it cannot decrypt when the payment manager's customer managed key policy denies the manager's execution role kms:Decrypt for that manager's encryption context, so a connector listing under a fenced key is indistinguishable from one under a usable key.

AWS: Smithy (com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl): ListPaymentConnectors POST /payments/managers/{paymentManagerId}/connectors-list, 200, output member `paymentConnectors` (PaymentConnectorSummaries, required), paginated by nextToken; it models AccessDeniedException (client, 403), ValidationException (client, 400), ThrottlingException (429) and InternalServerException (500). DeletePaymentConnector is DELETE /payments/managers/{paymentManagerId}/connectors/{paymentConnectorId}, HTTP 202, required output member `status` (PaymentConnectorStatus) plus `paymentConnectorId`, and models ResourceNotFoundException (client, 404). GetPaymentConnector is GET on the same path and models ResourceNotFoundException (404). Recorded behavior (the model says nothing about masking): after kms:PutKeyPolicy adds a Deny of kms:Decrypt for the execution-role principal conditioned on StringEquals kms:EncryptionContext:aws:payments-manager:arn = the manager's ARN, the connector's row in ListPaymentConnectors reports `name` as the fixed literal mask `[UNAVAILABLE]` while `status` stays `READY` — i.e. the encryption-derived members are withheld but the row itself is still listed. Deletion needs no decryption, so DeletePaymentConnector under that same denied key still succeeds: HTTP 202 with `paymentConnectorId` = the requested id and `status` = `DELETING`; a subsequent GetPaymentConnector of it answers 404 ResourceNotFoundException with message `Payment connector not found: <paymentConnectorId>` (fixed text `Payment connector not found: ` plus the connector id from the request), a second DeletePaymentConnector of the removed connector answers 404 ResourceNotFoundException with message `Payment connector not found: connectorId=<paymentConnectorId>, managerId=<paymentManagerId>` (fixed text `Payment connector not found: connectorId=`, `, managerId=` with both ids taken from the request), and ListPaymentManagers still lists the manager with status `READY`.

Emulator: the listing keeps answering the connector's real `name` (the name supplied to CreatePaymentConnector) after the key policy denies the execution role Decrypt. The check re-reads ListPaymentConnectors through its full backoff ladder waiting for the `[UNAVAILABLE]` mask, never sees it, and the check exhausts its budget — replay reports `Check timed out after 60.0s`. Hypothesis: because no mask ever appears, the replay never reaches the calls after it, so the emulator's DeletePaymentConnector-under-a-denied-key response (202/`DELETING`), the two ResourceNotFoundException messages above and the post-delete ListPaymentManagers row are all still unverified for this path; the observable divergence is the unmasked listing. The emulator stores kmsKeyArn on the payment manager and never consults KMS for it, so no read of a connector is encryption-gated.

Why: a client that fences a payments key with a key-policy Deny (the documented way to cut AgentCore payments off from a manager's credentials) sees the connector's fields served in clear and cannot tell a readable connector from an unreadable one; code that branches on the `[UNAVAILABLE]` mask is dead, and an operator auditing which managers lost access to their key gets the wrong answer. It also leaves the deliberately-still-allowed path (delete needs no decryption) unexercised, so a client cannot rely on deletion working while the key is fenced.

Fix: the ListPaymentConnectors read projection (services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/ops/list_payment_connectors.rs and the PaymentConnectorRecord::summary rendering it shares with GetPaymentConnector in src/state.rs), which must evaluate the manager's key policy for the execution role against the manager's encryption context and mask the encryption-derived members, plus the DeletePaymentConnector handler/state so deletion stays allowed and its not-found messages match. Related but NOT covering this: open issue 20261217T025403Z-bedrock-agentcore-control-kms-7-net-new-causes.md, whose Cause 6 names only GetPaymentConnector masking (check get-payment-connector-masks-fields-unavailable-while-key-denies-execution-role) and the payment-manager create/update key validation; the listing projection and the delete-under-denied-key path are not in its trace list.

Traces: bedrock-agentcore-control__kms.delete-payment-connector-succeeds-while-key-denies-execution-role.

## Evidence
Replay output for bedrock-agentcore-control__kms.delete-payment-connector-succeeds-while-key-denies-execution-role: `Error: Check timed out after 60.0s`.

The check creates a SYMMETRIC_DEFAULT ENCRYPT_DECRYPT key, an execution role trusted by bedrock-agentcore.amazonaws.com, a StripePrivy payment credential provider, a payment manager (authorizerType AWS_IAM, kmsKeyArn = that key) that it waits to READY, and a connector it waits to READY. It then calls kms:PutKeyPolicy adding `{"Sid":"BlockFieldUnwrap","Effect":"Deny","Principal":{"AWS":<execution role ARN>},"Action":"kms:Decrypt","Resource":"*","Condition":{"StringEquals":{"kms:EncryptionContext:aws:payments-manager:arn":<manager ARN>}}}` and re-reads ListPaymentConnectors up to ten times with backoff asserting
  (row['name'], row['status']) == ('[UNAVAILABLE]', 'READY')
Expected: the row's name is the mask `[UNAVAILABLE]` with status `READY`.
Actual: the row keeps reporting the connector's real name, so the retry ladder runs to the 60 s budget and the check never reaches its later assertions:
  - DeletePaymentConnector -> HTTP 202, {paymentConnectorId: <id>, status: 'DELETING'}
  - GetPaymentConnector of the deleted connector -> 404 ResourceNotFoundException 'Payment connector not found: <connectorId>'
  - second DeletePaymentConnector -> 404 ResourceNotFoundException 'Payment connector not found: connectorId=<connectorId>, managerId=<managerId>'
  - ListPaymentManagers still lists the manager with status 'READY'
In each message above the quoted text is fixed and only the connector/manager ids come from the request.

## Steps to Reproduce
1. kms:CreateKey (KeySpec=SYMMETRIC_DEFAULT, KeyUsage=ENCRYPT_DECRYPT) with a policy letting the account's root govern the key.
2. iam:CreateRole for a role trusted by bedrock-agentcore.amazonaws.com and allow it kms:GenerateDataKey/Decrypt/DescribeKey on that key.
3. bedrock-agentcore-control CreatePaymentCredentialProvider (StripePrivy), then CreatePaymentManager(authorizerType=AWS_IAM, roleArn=<that role>, kmsKeyArn=<that key>) and wait for status READY.
4. CreatePaymentConnector(paymentManagerId=<manager>, name=<connector name>, type=StripePrivy, credentialProviderConfigurations=[{stripePrivy:{credentialProviderArn:<provider>}}]) and wait for status READY.
5. kms:PutKeyPolicy adding a Deny of kms:Decrypt for the execution-role principal conditioned on StringEquals kms:EncryptionContext:aws:payments-manager:arn = the manager's ARN.
6. Call ListPaymentConnectors(paymentManagerId=<manager>) repeatedly -> the emulator keeps returning the connector's real `name`; AWS returns `name` = '[UNAVAILABLE]' with `status` = 'READY'.
7. Call DeletePaymentConnector(paymentManagerId, paymentConnectorId) under that denied key -> AWS answers 202 with status 'DELETING'; then GetPaymentConnector answers 404 'Payment connector not found: <connectorId>', a second delete answers 404 'Payment connector not found: connectorId=<connectorId>, managerId=<managerId>', and ListPaymentManagers still lists the manager READY.
