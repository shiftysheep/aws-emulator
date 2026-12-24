Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle
Issue-Key: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle|_poll#7|Timeout|return last
Issue-Finder-Service: com.amazonaws.mq#mq
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.mq#mq
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# lambda__mq: the RabbitMQ event-source-mapping lifecycle reaches no verdict — the broker/ESM estate never becomes observable and the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEventSourceMapping

## Description
Cause 1 of 1 — a CloudFormation-deployed RabbitMQ broker plus a Lambda event source mapping that polls an undeclared queue never reaches any observable state, so the whole negative-delivery lifecycle is consumed by the harness budget without a single phase completing.

AWS: recorded behavior only for the timing; the modelled surface is mq DescribeBroker (Smithy: GET /v1/brokers/{BrokerId}, output BrokerState: enum BrokerState, EngineType: enum EngineType, BrokerArn, BrokerInstances; errors BadRequestException 400 / ForbiddenException 403 / NotFoundException 404 / InternalServerErrorException 500) and lambda GetEventSourceMapping/ListEventSourceMappings. On real AWS the recorded run shows: the stack's five resources (AWS::SecretsManager::Secret, AWS::AmazonMQ::Broker, AWS::IAM::Role, AWS::Lambda::Function, AWS::Lambda::EventSourceMapping) all settle CREATE_COMPLETE; DescribeBroker reports BrokerState RUNNING and EngineType spelled 'RabbitMQ' for a broker created with EngineType 'RABBITMQ'; the mapping stays State 'Enabled' and its LastProcessingResult settles on the fixed text 'PROBLEM: Failed to connect with event source.' while the queue it names is undeclared; the broker's management API answers 200 for the vhost queue list, 404 for the undeclared queue and an empty connection list; and after the queue is declared (201) and one message published ({"routed": true}) the consumer's log line appears and the mapping is still 'Enabled'. Every one of those values except the fixed strings is read from the request or from prior responses (broker id, broker ARN, mapping UUID, function name/ARN, queue name, vhost, marker) — only the LastProcessingResult sentence, the 'RabbitMQ' spelling and the HTTP statuses are fixed text.

Emulator: the check produces no verdict at all. The replay reports only 'Check timed out after 60.0s' — the deploy phase (stack create, the five CREATE_COMPLETEs, then polling GetEventSourceMapping until LastProcessingResult starts with 'PROBLEM') never finishes, so nothing downstream (the solve trajectory, the queue-declaration positive control, cleanup and destroy) is ever exercised. The emulator answers every call locally, so a replay that cannot get past provisioning inside 60 s means some leg of the estate never settles — the stack never reaches a terminal status, the broker never reports RUNNING, or the mapping's LastProcessingResult is never written — rather than that real latency was being reproduced. Hypothesis: this shares a root cause with the already-filed CloudFormation AmazonMQ broker-stack failures (20261216T150251Z-cloudformation-mq-a-valid-aws-amazonmq-broker-stack.md, which records such stacks ending ROLLBACK_COMPLETE); those issues cover the cloudformation__mq checks only and do not carry this check's replay key.

Why: a client that deploys the documented Lambda-with-Amazon-MQ pattern (https://docs.aws.amazon.com/lambda/latest/dg/with-mq.html) can never diagnose a misconfigured mapping against the emulator. The mapping's durable fault record (State 'Enabled' + LastProcessingResult 'PROBLEM: Failed to connect with event source.') is the only signal AWS gives for a queue that was never declared, and consumers of it — dashboards, runbooks, retries keyed on LastProcessingResult — hang instead of reading it.

Fix: the RabbitMQ event-source-mapping poller state in the Lambda service (the State/LastProcessingResult transition for an mq event source) together with the AmazonMQ broker provisioning that must report BrokerState RUNNING to a polling client, and the CloudFormation provisioning of AWS::AmazonMQ::Broker / AWS::Lambda::EventSourceMapping that must reach CREATE_COMPLETE.

Traces: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle (killed at the 60 s cap, no phase recorded).

## Evidence
Expected (recorded AWS run): stack resources {BrokerSecret: AWS::SecretsManager::Secret CREATE_COMPLETE, RabbitMqBroker: AWS::AmazonMQ::Broker CREATE_COMPLETE, ConsumerRole: AWS::IAM::Role CREATE_COMPLETE, RabbitMqConsumer: AWS::Lambda::Function CREATE_COMPLETE, RabbitMQEventSource: AWS::Lambda::EventSourceMapping CREATE_COMPLETE}; DescribeBroker BrokerState='RUNNING', EngineType='RabbitMQ'; GetEventSourceMapping State='Enabled' with LastProcessingResult='PROBLEM: Failed to connect with event source.'; management API 200 for the vhost queue list, 404 for the undeclared queue, [] connections; after declaring the queue 201 and publishing {'routed': true}, the consumer log carries the delivered line and the mapping is still 'Enabled'.

Actual (emulator): no response was ever asserted — the replay ends with 'Error: Check timed out after 60.0s'. The deploy phase never completed, so neither the CREATE_COMPLETE set nor any GetEventSourceMapping LastProcessingResult value was observed.

## Steps to Reproduce
1. CreateStack a template with AWS::SecretsManager::Secret, a RABBITMQ AWS::AmazonMQ::Broker, an IAM role, a Node.js AWS::Lambda::Function and an AWS::Lambda::EventSourceMapping whose SourceAccessConfiguration is BASIC_AUTH on the secret and whose Queues names a queue that is never declared on the broker.
2. Poll DescribeStackResources until the five resources are CREATE_COMPLETE and DescribeBroker reports BrokerState 'RUNNING'.
3. Poll GetEventSourceMapping(UUID=<the stack's mapping id>) and read State and LastProcessingResult.
4. Observe against the emulator that steps 2-3 never settle: the sequence is still polling when the 60 s replay budget expires, so no State/LastProcessingResult pair is ever returned.
