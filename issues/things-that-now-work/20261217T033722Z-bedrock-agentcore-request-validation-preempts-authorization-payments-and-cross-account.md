Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-create-instrument-manager-arn-and-connector-pattern-edges
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-create-instrument-manager-arn-and-connector-pattern-edges bedrock-agentcore-create-instrument-type-enum-edge bedrock-agentcore-create-instrument-user-and-agent-header-length-edges payment-balance-chain-and-token-enum-edges payment-balance-manager-arn-and-connector-id-pattern-edges payment-balance-user-and-agent-header-length-edges payment-session-create-manager-arn-and-client-token-pattern-edges bedrock-agentcore-runtime-command-account-id-pattern
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|CreatePaymentInstrument|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|CreatePaymentInstrument|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore|CreatePaymentInstrument|4xx->4xx|status
Issue-Key: bedrock-agentcore|GetPaymentInstrumentBalance|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|GetPaymentInstrumentBalance|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore|GetPaymentInstrumentBalance|4xx->4xx|status
Issue-Key: bedrock-agentcore|CreatePaymentSession|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|CreatePaymentSession|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore|CreatePaymentSession|4xx->4xx|status
Issue-Key: bedrock-agentcore|InvokeAgentRuntimeCommand|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|InvokeAgentRuntimeCommand|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore|InvokeAgentRuntimeCommand|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 29e468c2b9da7f676a8117659c50c6683c4dfb0b

# Request validation preempts authorization: payments and cross-account runtime calls answer 400 ValidationException where AWS answers 403

> _Note: this issue was identified against the code base at commit `29e468c2b9da7f676a8117659c50c6683c4dfb0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePaymentInstrument

## Description
4 causes. The emulator runs structural/pattern/enum validation of the whole input BEFORE it resolves the referenced resource and authorizes the caller, so requests AWS refuses with a 403 class error come back as a 400 ValidationException with a constraint message. The ordering, not the individual constraints, is the defect.

Cause 1 of 4: CreatePaymentInstrument — a request whose paymentManagerArn names a payment manager the account does not own, submitted together with a paymentConnectorId that does not match the modeled pattern.
  AWS: Smithy: CreatePaymentInstrument input paymentManagerArn/paymentConnectorId (PaymentConnectorId @pattern ([0-9a-z_][-]?){1,100}-[0-9a-z]{10}); modeled errors include AccessDeniedException (httpError 403) and ValidationException (httpError 400). Recorded response: HTTP 403 with message 'Payment manager not found' — fixed text, no variable part. The manager-ownership check runs first.
  Emulator: HTTP 400, x-amzn-errortype 'ValidationException', message "1 validation error detected: Value at 'paymentConnectorId' failed to satisfy constraint: Member must satisfy regular expression pattern: ([0-9a-z_][-]?){1,100}-[0-9a-z]{10}".
  Why: a client probing authorization sees a retryable-looking input error instead of the permanent 403 refusal, and SDK error-type dispatch selects ValidationException, so AccessDeniedException handlers never run.
  Fix: CreatePaymentInstrument handler — move payment-manager resolution/authorization ahead of member validation.
  Traces: bedrock-agentcore-create-instrument-manager-arn-and-connector-pattern-edges#task#2 (cluster also covers bedrock-agentcore-create-instrument-type-enum-edge#task#1, #task#2, bedrock-agentcore-create-instrument-user-and-agent-header-length-edges#task#3).

Cause 2 of 4: GetPaymentInstrumentBalance — unknown payment manager plus an out-of-set `chain` enum value.
  AWS: Smithy: GetPaymentInstrumentBalance.chain -> BlockchainChainId (enum), errors AccessDeniedException 403 / ValidationException 400. Recorded response: HTTP 403, message 'Payment manager not found' (fixed text).
  Emulator: HTTP 400, x-amzn-errortype 'ValidationException', message "1 validation error detected: Value at 'chain' failed to satisfy constraint: Member must satisfy enum value set: [SOLANA_DEVNET, SOLANA, BASE_SEPOLIA, BASE, ETHEREUM]".
  Why: same class inversion on a read path; callers cannot distinguish a bad enum from an inaccessible manager.
  Fix: GetPaymentInstrumentBalance handler — manager lookup before input validation.
  Traces: payment-balance-chain-and-token-enum-edges#task#1 (cluster also covers #task#3, payment-balance-manager-arn-and-connector-id-pattern-edges#task#3, payment-balance-user-and-agent-header-length-edges#task#3).

Cause 3 of 4: CreatePaymentSession — unknown payment manager plus a clientToken that violates its pattern.
  AWS: Smithy: ClientToken @pattern [a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}, @length 33..256; errors AccessDeniedException 403 / ValidationException 400. Recorded response: HTTP 403, message 'Payment manager not found'.
  Emulator: HTTP 400, x-amzn-errortype 'ValidationException', message "1 validation error detected: Value at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}".
  Why: as above; idempotency-token retries are misdiagnosed as a permissions-independent client bug.
  Fix: CreatePaymentSession handler — reorder authorization vs validation.
  Traces: payment-session-create-manager-arn-and-client-token-pattern-edges#task#3.

Cause 4 of 4: InvokeAgentRuntimeCommand — an `accountId` query parameter naming a foreign/short account id.
  AWS: Smithy: InvokeAgentRuntimeCommand.accountId httpQuery accountId @pattern ^[0-9]{12}$; errors AccessDeniedException 403 / ValidationException 400. Recorded response: HTTP 403 whose message is AWS's standard IAM denial template: fixed text 'User: <caller principal ARN> is not authorized to perform: bedrock-agentcore:InvokeAgentRuntimeCommand on resource: <agent runtime ARN>', with the principal ARN taken from the signing credentials and the resource ARN built from the request's account id and runtime name. AWS authorizes the cross-account invoke before applying the accountId pattern.
  Emulator: HTTP 400, x-amzn-errortype 'ValidationException', message "1 validation error detected: Value at 'accountId' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9]{12}".
  Why: cross-account invoke denials are reported as malformed input, so clients retry instead of fixing resource policy.
  Fix: InvokeAgentRuntimeCommand handler — authorize the target runtime ARN (including the accountId override) before validating accountId.
  Traces: bedrock-agentcore-runtime-command-account-id-pattern#task#2 (cluster also covers #task#3).

Related but NOT covering these: open issue 20261216T194527Z-bedrock-agentcore-control-identifier-pattern-validation-preempts-authorization-where-aws-answers.md reports the same ordering fault on the bedrock-agentcore CONTROL plane; these four are data-plane operations and are not referenced by it.

## Evidence
CreatePaymentInstrument: expected 403 'Payment manager not found'; got 400 ValidationException "...Value at 'paymentConnectorId' failed to satisfy constraint: Member must satisfy regular expression pattern: ([0-9a-z_][-]?){1,100}-[0-9a-z]{10}".
GetPaymentInstrumentBalance: expected 403 'Payment manager not found'; got 400 ValidationException "...Value at 'chain' failed to satisfy constraint: Member must satisfy enum value set: [SOLANA_DEVNET, SOLANA, BASE_SEPOLIA, BASE, ETHEREUM]".
CreatePaymentSession: expected 403 'Payment manager not found'; got 400 ValidationException "...Value at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}".
InvokeAgentRuntimeCommand: expected 403 'User: <principal arn> is not authorized to perform: bedrock-agentcore:InvokeAgentRuntimeCommand on resource: <runtime arn>'; got 400 ValidationException "...Value at 'accountId' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9]{12}". In all four the x-amzn-errortype header also changes from the 403 error shape to ValidationException.

## Steps to Reproduce
1. Replay fixture bedrock-agentcore-create-instrument-manager-arn-and-connector-pattern-edges, step task#2 (representative).
2. Replay payment-balance-chain-and-token-enum-edges#task#1, payment-session-create-manager-arn-and-client-token-pattern-edges#task#3 and bedrock-agentcore-runtime-command-account-id-pattern#task#2.
3. Each step sends an invalid member together with a payment manager / account the caller cannot access; compare the HTTP status, x-amzn-errortype and message with the recording.
