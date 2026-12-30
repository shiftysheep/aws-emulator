Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__kafka.deploy-msk-configuration-server-properties-update-adds-revision-in-place cloudformation__kafka.deploy-msk-configuration-update-unknown-property-rejected-and-rolled-back
Issue-Key: cloudformation__kafka.deploy-msk-configuration-server-properties-update-adds-revision-in-place|run#19|AssertionError|assert status == "UPDATE_COMPLETE", (
Issue-Key: cloudformation__kafka.deploy-msk-configuration-update-unknown-property-rejected-and-rolled-back|run#17|AssertionError|assert rows[-3:] == [("BrokerConfig", "UPDATE_FAILED"), ("BrokerConfig", "UPDATE_COMPLETE"),
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.kafka#Kafka
Issue-Commit: e80e83a00c274f8919f6def5569d2212e133cb36

# cloudformation__kafka: an AWS::MSK::Configuration update always fails, so every configuration stack update rolls back

> _Note: this issue was identified against the code base at commit `e80e83a00c274f8919f6def5569d2212e133cb36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Cause 1 of 1: the AWS::MSK::Configuration resource provider cannot update an existing configuration, so every UpdateStack touching one ends UPDATE_ROLLBACK_COMPLETE.
AWS: changing an AWS::MSK::Configuration's ServerProperties is an in-place update — Kafka's UpdateConfiguration adds a new revision to the same configuration ARN and the stack ends UPDATE_COMPLETE with the resource UPDATE_COMPLETE. An update that introduces an unknown server property is refused by Kafka and the stack rolls back with the resource's UPDATE_FAILED reason carrying the service's refusal (Resource handler returned message: "<service message> (Service: Kafka, Status Code: <code>, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: <code>)) — fixed text around values from the service response. The exact service message is recorded behavior only.
Emulator: both legs produce the same rows — ('BrokerConfig','UPDATE_FAILED') then ('<stack>','UPDATE_ROLLBACK_COMPLETE') — the valid ServerProperties revision update fails identically to the invalid one, so the provider is failing on the update itself rather than on the property under test.
Why: no client can revise an MSK configuration through CloudFormation: a legitimate revision reports a failed stack update, and the rollback reason does not tell an invalid property apart from an unsupported operation.
Fix: the AWS::MSK::Configuration resource provider's update handler (UpdateConfiguration / revision handling) and the failure reason it reports.
Traces: both failing check ids below; they are the valid and invalid legs of the same update handler.

## Evidence
cloudformation__kafka.deploy-msk-configuration-server-properties-update-adds-revision-in-place — AssertionError: update ended 'UPDATE_ROLLBACK_COMPLETE': [('BrokerConfig','CREATE_COMPLETE'), ('<stack>','CREATE_COMPLETE'), ('BrokerConfig','UPDATE_FAILED'), ('<stack>','UPDATE_ROLLBACK_COMPLETE')] (assert status == "UPDATE_COMPLETE").
cloudformation__kafka.deploy-msk-configuration-update-unknown-property-rejected-and-rolled-back — AssertionError: update and rollback rows [('BrokerConfig','CREATE_COMPLETE'), ('<stack>','CREATE_COMPLETE'), ('BrokerConfig','UPDATE_FAILED'), ('<stack>','UPDATE_ROLLBACK_COMPLETE')].

## Steps to Reproduce
Replay the behavioral suite and re-run both check ids in trace_ids: CreateStack with an AWS::MSK::Configuration, then UpdateStack changing only its ServerProperties and poll DescribeStackEvents/DescribeStacks (expect UPDATE_COMPLETE and a new revision on the same configuration ARN); repeat with an unknown server property and read the resource's UPDATE_FAILED reason.
