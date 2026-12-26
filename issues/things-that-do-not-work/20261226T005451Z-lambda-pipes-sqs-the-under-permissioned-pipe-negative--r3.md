Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__pipes__sqs.deploy-pipes-missing-role-negative
Issue-Key: lambda__pipes__sqs.deploy-pipes-missing-role-negative|run#18|Timeout|resp = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.pipes#Pipes com.amazonaws.sqs#AmazonSQS
Issue-Commit: f01d9d8d0ee08c4e0b8f6ae764b03ed7eb3355bd

# lambda__pipes__sqs: the under-permissioned-pipe negative reaches no verdict — the stack's positive-control AWS::Pipes::Pipe relays nothing to its Lambda target, so the check is killed at its budget

> _Note: this issue was identified against the code base at commit `f01d9d8d0ee08c4e0b8f6ae764b03ed7eb3355bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
1 net-new root cause (Cause 1 of 1) in the EventBridge Pipes delivery path as reached through CloudFormation, carrying a replay key no open issue holds. Failing check id: lambda__pipes__sqs.deploy-pipes-missing-role-negative.

AWS: recorded behavior only for the delivery itself — the Pipes Smithy model (services/service-com-amazonaws-pipes-pipes) describes CreatePipe's RoleArn, Source/SourceParameters (PipeSourceSqsQueueParameters{BatchSize @range 1..10000}) and Target/TargetParameters (LambdaFunctionParameters.InvocationType) but says nothing about whether records move. The recording shows a single CloudFormation stack holding two parallel SQS -> Pipe -> Lambda -> result-queue chains: the 'Good' chain whose pipe role grants sqs:ReceiveMessage, sqs:DeleteMessage and sqs:GetQueueAttributes on its source queue plus lambda:InvokeFunction on its target, and the 'Bad' chain whose pipe role deliberately grants only sqs:GetQueueAttributes so the pipe can never poll. The stack reaches CREATE_COMPLETE; a message sent to the Good source queue is relayed by the pipe, invokes the forwarder function and arrives on the Good result queue within seconds, while a message sent to the Bad source queue never reaches the Bad result queue. Both legs — the positive control and the permission-denied negative — are judged from the result queues; no AWS call in the scenario is refused.

Emulator: the scenario produces no observable step at all. The replay ends as `Error: Check timed out after 60.0s`, so neither the positive-control assertion (the Good chain's message reaching its result queue) nor the negative assertion (the Bad chain's message never reaching its result queue) is ever evaluated. The two chains are indistinguishable because neither delivers: a pipe with a fully sufficient role moves nothing, exactly as one with an insufficient role moves nothing, and no error code, pipe StateReason or log record anywhere explains the silence.

Why: an under-permissioned pipe is supposed to be diagnosable by contrast with a correctly permissioned twin. When no pipe delivers, a client cannot tell a missing sqs:ReceiveMessage grant from a dead poller, so every Pipes IAM-scoping guide is unverifiable against the emulator; and a client deploying a correct SQS -> Pipe -> Lambda chain by CloudFormation gets a stack that reports CREATE_COMPLETE and a pipe that reports a healthy state while moving zero records, with nothing refused to signal it.

Fix: the pipe poller and delivery path of the Pipes service for a pipe created through the CloudFormation AWS::Pipes::Pipe resource — consuming from the SQS source under the pipe's RoleArn, invoking the Lambda target, and deleting the consumed message — together with the authorization check that must make the under-permissioned pipe's failure to poll distinguishable from the permitted pipe's success.

Related already-filed work, named rather than relied on: the open issue 20261222T005020Z-lambda-pipes-sqs-a-cloudformation-deployed-aws-pipes--r6.md describes the same silence for the sibling check lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive and carries only that check's replay key; the resolved issues 20261216T220230Z-lambda-pipes-sqs-a-cloudformation-deployed-pipe-with.md and 20261220T104110Z-lambda-pipes-sqs-createpipe-s-wrong-target-parameter.md claimed the CloudFormation-declared pipe delivery gap and are marked fixed, yet this check still reaches no verdict. Neither open nor resolved work carries deploy-pipes-missing-role-negative's replay key, so none of it covers this check.

Caveat recorded honestly: the only emulator-side signal here is the budget kill, so the timeout proves that the verdict is never reached rather than pinpointing the stage by itself; the divergence to fix is the absence of any relay from the Good source queue to the Good result queue, which is observable well inside the budget once the poller works.

## Evidence
Check: lambda__pipes__sqs.deploy-pipes-missing-role-negative [mismatch]
  Error: Check timed out after 60.0s

Stack (one template, two chains): AWS::SQS::Queue SourceQueueGood/SourceQueueBad/ResultQueueGood/ResultQueueBad; AWS::IAM::Role LambdaExecRole trusting lambda.amazonaws.com with sqs:SendMessage on both result queues and logs:CreateLogGroup/CreateLogStream/PutLogEvents on *; AWS::Lambda::Function ForwarderFunctionGood/ForwarderFunctionBad (python3.12, inline ZipFile) each forwarding every record's `body` to the queue named by env RESULT_QUEUE_URL; AWS::IAM::Role PipeRoleGood trusting pipes.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on SourceQueueGood plus lambda:InvokeFunction on ForwarderFunctionGood; AWS::IAM::Role PipeRoleBad granting only sqs:GetQueueAttributes on SourceQueueBad; and the two AWS::Pipes::Pipe resources.

Expected (AWS, recorded): after CREATE_COMPLETE, a message sent to SourceQueueGood appears on ResultQueueGood (the positive control), and a message sent to SourceQueueBad never appears on ResultQueueBad (the negative). No status code or error code diverges — CreateStack, describe_stacks and both sqs:SendMessage calls all succeed.

Actual (emulator): nothing is ever received from ResultQueueGood; the receive loop consumes the whole budget and the check is killed before either assertion runs. The permitted pipe and the under-permissioned pipe produce the same observable result (no delivery), so the negative cannot be told apart from a broken positive control.

## Steps to Reproduce
1. cloudformation:CreateStack (Capabilities CAPABILITY_IAM, CAPABILITY_NAMED_IAM) with the template described above: four AWS::SQS::Queue resources, one AWS::IAM::Role for the two forwarder functions, two AWS::Lambda::Function forwarders, PipeRoleGood (sqs:ReceiveMessage + sqs:DeleteMessage + sqs:GetQueueAttributes on SourceQueueGood and lambda:InvokeFunction on ForwarderFunctionGood) and PipeRoleBad (only sqs:GetQueueAttributes on SourceQueueBad), and two AWS::Pipes::Pipe resources wiring each source queue to its forwarder with SourceParameters={'SqsQueueParameters':{'BatchSize':1}} and TargetParameters={'LambdaFunctionParameters':{'InvocationType':'REQUEST_RESPONSE'}}; Outputs for the four queue URLs.
2. Poll describe_stacks until CREATE_COMPLETE and read the output URLs.
3. sqs:SendMessage a uniquely marked body to SourceQueueGood and another to SourceQueueBad.
4. sqs:ReceiveMessage on ResultQueueGood (WaitTimeSeconds=5) and on ResultQueueBad.
   Expected: the Good marker arrives on ResultQueueGood; the Bad marker never arrives on ResultQueueBad.
   Actual: nothing arrives on either; the poll runs until the check is killed at its 60 s budget.
