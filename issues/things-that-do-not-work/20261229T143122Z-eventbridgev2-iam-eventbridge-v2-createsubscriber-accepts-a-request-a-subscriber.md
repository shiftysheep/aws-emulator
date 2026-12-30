Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: eventbridgev2__iam.create-subscriber-grant-on-exact-subscriber-name-rejected-prefix-grant-allowed
Issue-Key: eventbridgev2__iam.create-subscriber-grant-on-exact-subscriber-name-rejected-prefix-grant-allowed|_code_and_message#21|AssertionError|raise AssertionError("the request was accepted, expected AccessDeniedException")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.eventbridgev2#AWSEventsV2 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# EventBridge v2 CreateSubscriber accepts a request a subscriber-name-scoped grant does not cover

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSubscriber

## Description
Cause 1 of 1: a grant naming subscriber/<exact-name> does not match the subscriber/<name>/<id> resource the create actually produces, so AWS refuses the request; the emulator serves it.

AWS: recorded behavior only — IAM authorization is not in the Smithy model. CreateSubscriber is authorized against the subscriber resource ARN of the form .../subscriber/<name>/<id>, so an Allow whose Resource ends at subscriber/<exact-name> cannot match and the call is refused with AccessDeniedException and the message 'Access denied.' (fixed text, no variable parts), while a prefix grant covering subscriber/<stem>-*/* admits the same create.

Emulator: the create under the exact-name grant is accepted (no error raised), so the refusal and its message are never produced.

Why: a caller believes a narrowly scoped grant is sufficient; in AWS the same deployment fails, and here resources are created that the policy does not authorize.

Fix: the CreateSubscriber handler's authorization step — build the subscriber ARN it will mint (name and id) and evaluate it against the caller's policies before creating.

Traces: eventbridgev2__iam.create-subscriber-grant-on-exact-subscriber-name-rejected-prefix-grant-allowed.

## Evidence
Expected ('AccessDeniedException', 'Access denied.'); actual: 'the request was accepted, expected AccessDeniedException'.

## Steps to Reproduce
1. Create an event bus; grant a role CreateSubscriber on arn:aws:events:<region>:<account>:event-bus/<bus>/subscriber/<exact-name> only.
2. As that role, CreateSubscriber with Name=<exact-name>.
3. The subscriber is created instead of the call being refused with AccessDeniedException 'Access denied.'
