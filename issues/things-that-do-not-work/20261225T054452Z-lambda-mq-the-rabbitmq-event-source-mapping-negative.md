Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle
Issue-Key: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle|_poll#7|Timeout|return last
Issue-Finder-Service: com.amazonaws.mq#mq
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.mq#mq
Issue-Commit: 047ed81c1199098d80d67efa0705e28a7bc96b15

# lambda__mq: the RabbitMQ event-source-mapping negative-delivery lifecycle reaches no verdict — the deploy phase never converges and the check is killed at the 60 s cap

> _Note: this issue was identified against the code base at commit `047ed81c1199098d80d67efa0705e28a7bc96b15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEventSourceMapping

## Description
Cause 1 of 1: the deployed AWS::Lambda::EventSourceMapping against an AWS::AmazonMQ::Broker never reaches the steady state the scenario starts from, so the check is cut off before any of its four phases (deploy, solve, cleanup, destroy) grades. Failing check id: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle.

AWS: a RabbitMQ event source mapping whose configured queue was never declared on the broker is created, becomes State "Enabled", and durably records LastProcessingResult "PROBLEM: Failed to connect with event source." while the broker holds no consumer connection and the function is never invoked; declaring the queue and publishing one message then makes the SAME mapping deliver, and the mapping stays "Enabled" throughout. Recorded behavior only for the timings: the CloudFormation estate (secret, RABBITMQ broker, role, function, mapping) reaches CREATE_COMPLETE with the broker as the long pole, and the mapping moves Creating -> Enabled with that LastProcessingResult about 75 s after creation and holds it. Smithy: GetEventSourceMapping reports State and LastProcessingResult; DescribeBroker reports EngineType "RabbitMQ" for a broker created as "RABBITMQ".

Emulator: the check produced no assertion at all — it was killed with "Check timed out after 60.0s", i.e. the deploy phase (stack create to CREATE_COMPLETE for all five resources, then the poll for the mapping's PROBLEM LastProcessingResult) had not completed. Nothing downstream — the broker's management API, the absent-queue 404, the empty connection list, the never-invoked function, the post-declare delivery into the consumer's log, the destroy-and-reap — was ever exercised.

Why: a client cannot observe the documented failure mode of an MQ event source mapping at all. Code that waits on GetEventSourceMapping to leave Creating, or that keys recovery on LastProcessingResult "PROBLEM: Failed to connect with event source.", hangs against the emulator instead of converging; nothing that depends on an MQ-sourced mapping actually delivering can be developed or tested against it.

Fix: the AWS::AmazonMQ::Broker / AWS::Lambda::EventSourceMapping deploy path and the MQ event-source poller — the broker lifecycle must reach a RUNNING/CREATE_COMPLETE terminal state promptly, the mapping must transition Creating -> Enabled and publish LastProcessingResult from an actual connect attempt against the broker, and the broker's management endpoint must serve the queue/connection reads the scenario probes. Note: the check's internal budgets are generous (1200 s stack, 300 s mapping-fault poll); it is the emulator's non-convergence, not those budgets, that leaves it with no verdict — the same no-verdict shape already filed for other eventing lifecycles, e.g. 20261223T083535Z-dynamodb-lambda-logs-the-cloudformation-deployed-onyx-dynamodb--r3.md, which does not carry this check's replay key.

Traces: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle ("Check timed out after 60.0s", phase journal stopped in 'deploy').

## Evidence
Expected (AWS, as recorded): the stack's five resources report (AWS::SecretsManager::Secret, CREATE_COMPLETE), (AWS::AmazonMQ::Broker, CREATE_COMPLETE), (AWS::IAM::Role, CREATE_COMPLETE), (AWS::Lambda::Function, CREATE_COMPLETE), (AWS::Lambda::EventSourceMapping, CREATE_COMPLETE); then GetEventSourceMapping(UUID=<stack output>) answers State "Enabled" with LastProcessingResult exactly "PROBLEM: Failed to connect with event source."; DescribeBroker answers BrokerState "RUNNING" and EngineType "RabbitMQ"; GET /api/queues/<vhost> answers 200 without the configured queue, GET /api/queues/<vhost>/<queue> answers 404, GET /api/connections answers []; no /aws/lambda/<function> log group exists; PUT /api/queues/<vhost>/<queue> answers 201, POST .../amq.default/publish answers {"routed": true}, and the consumer's log then holds the line "Queue: <queue>::<vhost> Message: <marker>" with the mapping still "Enabled".
Actual (emulator): no phase graded — the run ended with "Check timed out after 60.0s" while still inside the deploy phase, so neither the five CREATE_COMPLETE resources nor the mapping's Enabled/PROBLEM steady state was ever observed.

## Steps to Reproduce
1. CreateStack with the rabbitmq-consumer-absent-queue template (SecretsManager secret, AWS::AmazonMQ::Broker EngineType RABBITMQ, IAM role, inline-Node Lambda, AWS::Lambda::EventSourceMapping on the broker ARN naming a queue that is never declared).
2. Poll DescribeStackResources until all five resources are CREATE_COMPLETE — observe the estate does not converge.
3. lambda.get_event_source_mapping(UUID=<EventSourceMappingId output>) -> expect State "Enabled" and LastProcessingResult "PROBLEM: Failed to connect with event source." within ~75 s; observe it is never reported.
4. mq.describe_broker(BrokerId=<id>) -> expect BrokerState "RUNNING", EngineType "RabbitMQ".
Replay: behavioral check lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle.
