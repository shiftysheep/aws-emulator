Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle
Issue-Key: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle|_poll#7|Timeout|return last
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.mq#mq
Issue-Commit: 76e99868ba614ebf5cfc0ef3e884f3446351e91f

# lambda__mq: the RabbitMQ consumer lifecycle never reaches a diagnosable state — GetEventSourceMapping never reports the broker connect failure and the check exhausts its budget

> _Note: this issue was identified against the code base at commit `76e99868ba614ebf5cfc0ef3e884f3446351e91f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEventSourceMapping

## Description
Cause 1 of 1: an Amazon MQ (RabbitMQ) event source mapping deployed by CloudFormation never reaches the observable state the scenario is built on, so the lifecycle check never gets past its deploy phase and is cut off by the harness budget (60s) with no verdict.

AWS: Lambda's GetEventSourceMapping (Smithy: GET /2015-03-31/event-source-mappings/{UUID}, output shape EventSourceMappingConfiguration, members State, LastProcessingResult, Queues, EventSourceArn, FunctionArn — all modelled as String/list, with no documented default) reports, for a mapping whose Amazon MQ broker is RUNNING but whose target queue was never declared on the vhost, State "Enabled" (nothing disables it) together with LastProcessingResult exactly "PROBLEM: Failed to connect with event source." — that fixed text is the whole value; it carries no variable part. Before that, CloudFormation must take the stack's BrokerSecret (AWS::SecretsManager::Secret), RabbitMqBroker (AWS::AmazonMQ::Broker), ConsumerRole (AWS::IAM::Role), RabbitMqConsumer (AWS::Lambda::Function) and RabbitMQEventSource (AWS::Lambda::EventSourceMapping) to CREATE_COMPLETE, and mq DescribeBroker must report BrokerState "RUNNING" and EngineType "RabbitMQ" (the response spelling, not the request enum "RABBITMQ"). Recorded behavior only for the timings: the recording reached Creating -> Enabled with that LastProcessingResult about 75s after mapping creation and held it for the next 600s.

Emulator: the check reports only `Error: Check timed out after 60.0s`. Every blocking wait in the check is a poll against the emulator: the stack-status poll to CREATE_COMPLETE, then `_poll(get_event_source_mapping(UUID=...), LastProcessingResult.startswith("PROBLEM"), timeout_s=300)`. The emulator satisfied none of them inside the harness budget, so no phase after "deploy" ran and nothing in the frozen trajectory (mq ListBrokers/DescribeBroker, lambda ListEventSourceMappings/GetFunction, the broker management-API legs, logs FilterLogEvents, lambda GetEventSourceMapping) was exercised. Every other deploy-e2e-lifecycle check in this suite completes inside the same 60s budget, so the budget is not the distinguishing factor — this estate stalls. Hypothesis: the mapping is created but its poller never runs, so LastProcessingResult stays unset/"No records processed" forever; a second candidate is that the stack itself never reaches CREATE_COMPLETE, which open issue 20261216T150251Z-cloudformation-mq-a-valid-aws-amazonmq-broker-stack.md describes for a valid AWS::AmazonMQ::Broker stack (that issue does not carry this check's replay key, so it is named here rather than relied on).

Why: a client that deploys the documented Lambda+Amazon MQ pattern (https://docs.aws.amazon.com/lambda/latest/dg/with-mq.html) and then polls GetEventSourceMapping to tell "misconfigured, cannot connect" from "healthy but idle" gets neither answer: the mapping never publishes a processing result, so the standard diagnostic loop (and any runbook or alarm built on LastProcessingResult) waits forever instead of surfacing the connect failure.

Fix: the Lambda event-source-mapping state machine for the Amazon MQ source type — the poller/state owner that transitions Creating -> Enabled and writes State, StateTransitionReason and LastProcessingResult — plus whatever gates the AWS::AmazonMQ::Broker leg of the stack from reaching CREATE_COMPLETE with BrokerState RUNNING. GetEventSourceMapping's serializer must then return those members rather than omitting them.

Traces: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle (mismatch, "Check timed out after 60.0s").

## Evidence
Expected (recorded AWS behavior): stack resources BrokerSecret/RabbitMqBroker/ConsumerRole/RabbitMqConsumer/RabbitMQEventSource all CREATE_COMPLETE; DescribeBroker BrokerState "RUNNING", EngineType "RabbitMQ"; GetEventSourceMapping State "Enabled" and LastProcessingResult "PROBLEM: Failed to connect with event source." within ~75s of creation; then the management-API legs show the vhost without the queue (GET /api/queues/<vhost>/<queue> -> 404), no connections, no Lambda log group, and after PUT /api/queues/<vhost>/<queue> -> 201 plus a publish, the handler's log line appears.

Actual (emulator): the check produced no assertion at all — `Error: Check timed out after 60.0s`. The deploy phase's polls (stack CREATE_COMPLETE; GetEventSourceMapping LastProcessingResult startswith "PROBLEM", timeout_s=300, interval_s=10) never became true inside the harness budget, so the frozen trajectory never fired and none of broker_state/esm_state/esm_result/esm_queues/queue_status/handler_is_stub was derived.

## Steps to Reproduce
1. Deploy the check's template (deployments/rabbitmq-consumer-absent-queue/template.json): a SecretsManager secret, an AWS::AmazonMQ::Broker (RabbitMQ), an IAM consumer role, an inline Node.js AWS::Lambda::Function and an AWS::Lambda::EventSourceMapping whose Queues names a queue that is never declared on the vhost.
2. Poll DescribeStacks until CREATE_COMPLETE, then mq DescribeBroker for BrokerState.
3. Poll lambda GetEventSourceMapping with the stack's EventSourceMappingId output and read State and LastProcessingResult.
4. Observe that LastProcessingResult never becomes "PROBLEM: Failed to connect with event source." (and that the preceding stack/broker states do not converge either), so the poll runs to its deadline.
