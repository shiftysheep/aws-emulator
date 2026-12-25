Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: deadline.delete-queue-with-an-active-limit-association-rejected
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline.delete-queue-with-an-active-limit-association-rejected|_refusal#16|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: 7b8e2ec5a846ec5d3a8b1c2cbe9ce8419eecb61f

# deadline DeleteQueue deletes a queue that still holds a limit association instead of refusing it with ConflictException (409)

> _Note: this issue was identified against the code base at commit `7b8e2ec5a846ec5d3a8b1c2cbe9ce8419eecb61f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteQueue

## Description
Cause 1 of 1: DeleteQueue does not treat an existing queue-limit association as a conflict, so a queue that is still associated with one or more limits is destroyed on request instead of being refused. Failing check id: deadline.delete-queue-with-an-active-limit-association-rejected.

AWS: Deadline Cloud refuses DeleteQueue while the queue still holds at least one queue-limit association. Smithy (services/service-com-amazonaws-deadline-deadline/smithy-model/com-amazonaws-deadline-deadline.json): DeleteQueue declares ConflictException with httpError 409 ('Your request has conflicting operations. This can occur if you're trying to perform more than one operation on the same resource at the same time.'); ConflictException carries required members message, reason (ConflictExceptionReason, values CONFLICT_EXCEPTION | CONCURRENT_MODIFICATION | RESOURCE_ALREADY_EXISTS | RESOURCE_IN_USE | STATUS_CONFLICT), resourceId ('The identifier of the resource in use.') and resourceType ('The type of the resource in use.'). The recorded behavior is HTTP 409 with Error.Code 'ConflictException' and Error.Message 'Request could not be completed: Queue is associated with one or more Limits.' — in that message the whole sentence is FIXED text for this error class; nothing in it is substituted from the request (the queue id travels in resourceId/resourceType, not in the message text). The caller must first stop the association (UpdateQueueLimitAssociation status=STOP_LIMIT_USAGE_AND_CANCEL_TASKS, wait for STOPPED) and delete it with DeleteQueueLimitAssociation; only then does the identical DeleteQueue succeed with 200 and an empty body, after which GetQueue on that queue answers ResourceNotFoundException 'Resource of type queue with id <queueId> does not exist.' (fixed text around the queue id taken from the request).

Emulator: DeleteQueue answers HTTP 200 with an empty body ({}) while the queue's limit association is ACTIVE and listed by ListQueueLimitAssociations. The handler at services/service-com-amazonaws-deadline-deadline/src/ops/delete_queue.rs removes the queue unconditionally after the farm/queue existence checks — it never consults the farm's queue-limit associations — and its module doc states the design choice explicitly ('none of them blocks the delete'). ConflictException is in the generated error enum but is never constructed. The association that pointed at the deleted queue is also left behind, so the limit keeps listing a queue that no longer exists.

Why: a client that relies on AWS's guard loses data silently. The destructive call AWS refuses (DeleteQueue deletes the queue and every job in it, unrecoverably) goes through here, so a caller that tries the delete expecting a 409 to tell it 'detach the limits first' destroys the queue and its jobs instead. Error-handling paths that catch ConflictException and run the stop/delete-association sequence are never exercised, and the emulator's store is left with dangling limit associations referencing a removed queueId, which corrupts every later ListQueueLimitAssociations/GetQueueLimitAssociation read on that limit.

Fix: the DeleteQueue handler's pre-delete validation (services/service-com-amazonaws-deadline-deadline/src/ops/delete_queue.rs handle()) must, before removing the queue from the farm, check the store for any queue-limit association whose queueId is the requested queue and return DeleteQueueErrorModeled::ConflictException (409) with reason RESOURCE_IN_USE, resourceId/resourceType naming the queue, and the fixed message above. The association state consulted lives in crate::state alongside the queue-fleet/queue-limit association records.

Traces: deadline.delete-queue-with-an-active-limit-association-rejected — creates a farm, two queues ('kept' and 'dropped') and a limit, associates both queues with the limit, waits until both associations read ACTIVE, then calls DeleteQueue on 'dropped' and asserts the refusal tuple ('ConflictException', 'Request could not be completed: Queue is associated with one or more Limits.'). The replay fails at line 143 with 'expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}}'. No open issue covers this operation: the nearest deadline issues (20261222T114545Z-deadline-createstorageprofile-never-refuses-a-client-token-re.md, 20261212T082448Z-deadline-list-replies-omit-modeled-members-and-serve.md) concern CreateStorageProfile idempotency, license-endpoint dnsName and list-reply members, not DeleteQueue's conflict guard.

## Evidence
Expected (AWS, and the check's assertion): DeleteQueue(farmId, queueId) while the queue holds an ACTIVE queue-limit association -> HTTP 409, Error.Code 'ConflictException', Error.Message 'Request could not be completed: Queue is associated with one or more Limits.' (fixed text; ConflictException's modeled reason=RESOURCE_IN_USE with resourceId/resourceType identifying the queue). The queue remains readable by GetQueue and its association keeps listing as ACTIVE under both queueId and limitId scopes.

Actual (emulator): HTTP 200 with an empty JSON body.
  AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '2', ...}, 'RetryAttempts': 0}}
  at check_deadline_delete_queue_with_an_active_limit_association_rejected.py line 143: got = _refusal(lambda: dl.delete_queue(farmId=farm_id, queueId=dropped))

Source: services/service-com-amazonaws-deadline-deadline/src/ops/delete_queue.rs lines 159-198 remove the queue (and its jobs/environments) with no association check; lines 6-11 of the module doc assert that limit associations 'go with it' and do not block the delete. ConflictException is declared for the op in the Smithy model and present in DeleteQueueErrorModeled (line 92) but never returned.

## Steps to Reproduce
1. deadline CreateFarm(displayName=<unique>) -> farmId.
2. deadline CreateQueue(farmId, displayName=<unique>) twice -> queueId 'kept' and queueId 'dropped'.
3. deadline CreateLimit(farmId, displayName=<unique>, amountRequirementName='amount.CompositorSeat', maxCount=2) -> limitId.
4. deadline CreateQueueLimitAssociation(farmId, queueId, limitId) for both queues; poll ListQueueLimitAssociations(farmId, limitId=limitId) until both read status 'ACTIVE'.
5. deadline DeleteQueue(farmId, queueId='dropped').
   Expected: HTTP 409 ConflictException 'Request could not be completed: Queue is associated with one or more Limits.'; GetQueue(farmId, 'dropped') still returns the queue and ListQueueLimitAssociations still lists both associations ACTIVE.
   Actual: HTTP 200 with an empty body; the queue is gone and the limit is left with an association naming a queueId that no longer exists.
6. For the positive control: UpdateQueueLimitAssociation(status='STOP_LIMIT_USAGE_AND_CANCEL_TASKS'), wait for 'STOPPED', DeleteQueueLimitAssociation, then DeleteQueue -> 200, and GetQueue -> ResourceNotFoundException 'Resource of type queue with id <queueId> does not exist.'
