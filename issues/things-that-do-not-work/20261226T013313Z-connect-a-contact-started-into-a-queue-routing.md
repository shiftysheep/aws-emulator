Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connect.task-references-transfer-and-chat-attribute-merge
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect.task-references-transfer-and-chat-attribute-merge|_until#33|AssertionError|raise AssertionError(f"{what} not seen within {budget_s:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 3b3f2e2269bfefe7eba769233da74e08912dbfb3

# connect: a contact started into a queue-routing flow is never enqueued — DescribeContact never reports Contact.QueueInfo

> _Note: this issue was identified against the code base at commit `3b3f2e2269bfefe7eba769233da74e08912dbfb3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeContact

## Description
Cause 1 of 1: the Connect emulator never runs the contact flow a contact is started into, so no contact is ever placed in a queue and a contact read reports no QueueInfo. Failing check: connect.task-references-transfer-and-chat-attribute-merge.

AWS: StartTaskContact "Initiates a flow to start a new task contact" — the task runs the flow named by ContactFlowId, and a flow whose actions route the contact to a queue (UpdateContactTargetQueue followed by TransferContactToQueue) parks the contact in that queue. Once queued, DescribeContact reports the contact with Contact$QueueInfo populated: Smithy Contact$QueueInfo -> QueueInfo { Id: QueueId, EnqueueTimestamp: Timestamp }, documented as "If this contact was queued, this contains information about the queue." QueueInfo.Id is the queue identifier the flow routed to (the QueueId CreateQueue minted for the request's queue), and EnqueueTimestamp is the instant the contact was added to the queue. A contact that is still waiting has no DisconnectTimestamp, and a task contact's Channel is TASK. There is no error or non-2xx involved here: DescribeContact answers 200 both in AWS and in the emulator; the divergence is a missing member of the success body and the missing state change behind it.

Emulator: StartTaskContact resolves ContactFlowId against the instance's flow inventory and then only writes a TaskContactRecord (services/service-com-amazonaws-connect-amazonconnectservice/src/ops/start_task_contact.rs) — the flow's actions are never interpreted, and nothing ever associates the contact with a queue. The projection that every contact read goes through emits no queue member at all: TaskContactRecord::to_contact builds the modelled Contact with `..Contact::default()` and sets no queue_info (services/.../src/state/task_contacts.rs:189-217, documented there as "a member describing something this service does not record for a task — a queue, an agent, a recording, an evaluation — is reported by no member at all"), and InstanceRecord::contact_detail (same file, lines 228-235) is the only reader DescribeContact uses (services/.../src/ops/describe_contact.rs:220). DescribeContact therefore keeps answering, indefinitely, a Contact carrying only Arn, Id, ContactAssociationId, InitiationMethod=API, Name, Channel=TASK, InitiationTimestamp and LastUpdateTimestamp — with neither QueueInfo nor DisconnectTimestamp — so the contact is neither queued nor ended.

Why: a client that starts a contact into a routing flow and waits for it to reach a queue — which is the normal Connect routing model, and what the check does — never observes QueueInfo and polls until its own deadline. Everything downstream of "the contact is in a queue" is unreachable: a transfer to another queue, the successor contact's QueueInfo/PreviousContactId, ListAssociatedContacts on the chain, and any queue-level view of waiting contacts. A contact that neither queues nor disconnects is also a state AWS never serves, so state machines written against AWS hang rather than fail.

Fix: the contact-flow execution and contact state of the Connect emulator — the StartTaskContact (and sibling StartChatContact) handler plus the contact records in src/state/task_contacts.rs — must apply the queue-routing actions of the flow the contact was started into, record the queue the contact was placed in together with the instant it was enqueued, and have the shared contact projection (TaskContactRecord::to_contact, reached through InstanceRecord::contact_detail) report that as Contact.QueueInfo { Id, EnqueueTimestamp }.

Traces: connect.task-references-transfer-and-chat-attribute-merge (the earlier steps of this check — UpdateContactAttributes/GetContactAttributes merge and ListContactReferences by type — pass; the check fails at the first read that requires the contact to have been routed).

## Evidence
Expected (AWS): after StartTaskContact(InstanceId, ContactFlowId=<flow whose actions are UpdateContactTargetQueue(QueueId=<intake queue ARN>) -> TransferContactToQueue>, Name=..., References={URL, STRING}), DescribeContact(InstanceId, ContactId=<task>) returns Contact with Channel="TASK" and QueueInfo={"Id": "<the intake queue's QueueId>", "EnqueueTimestamp": <timestamp>} and no DisconnectTimestamp.

Actual (emulator): DescribeContact answers 200 for the whole 30 s poll window with a Contact that has no QueueInfo member and no DisconnectTimestamp. Last read from the failing check:
  {'Arn': 'arn:aws:connect:<region>:<account>:instance/<instance-id>/contact/<contact-id>', 'Id': '<contact-id>', 'ContactAssociationId': '<contact-id>', 'InitiationMethod': 'API', 'Name': 'Card replacement follow-up', 'Channel': 'TASK', 'InitiationTimestamp': <ts>, 'LastUpdateTimestamp': <ts>}
(the ids, timestamps, region and account above are this run's values filling the template; the requirement is the presence of QueueInfo with the request's queue id, not these values.)

Assertion raised: AssertionError: the task waiting in the intake queue not seen within 30s; last read {...as above...}

Code: services/service-com-amazonaws-connect-amazonconnectservice/src/state/task_contacts.rs:189-217 constructs the modelled Contact with no queue_info; src/ops/start_task_contact.rs:338-369 stores the task record without interpreting the flow.

## Steps to Reproduce
1. CreateInstance (CONNECT_MANAGED) and wait for InstanceStatus ACTIVE.
2. CreateHoursOfOperation, then CreateQueue twice ("intake", "escalation") against those hours.
3. CreateContactFlow of Type CONTACT_FLOW whose content is {"Version":"2019-10-30","StartAction":"target","Actions":[UpdateContactTargetQueue(QueueId=<intake QueueArn>) -> TransferContactToQueue -> DisconnectParticipant]}.
4. StartTaskContact(InstanceId, ContactFlowId=<that flow>, Name="Card replacement follow-up", References={"ticket":{"Type":"URL",...},"summary":{"Type":"STRING",...}}).
5. Poll DescribeContact(InstanceId, ContactId=<the task contact>) and look for Contact.QueueInfo.Id == the intake QueueId (or a DisconnectTimestamp).
   Observed: neither member ever appears; the contact stays queue-less and open forever.
   Replay: connect.task-references-transfer-and-chat-attribute-merge
