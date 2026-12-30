Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda.deploy-stack-lambda-hook-payload-empties-the-template-on-delete-and-keeps-the-previous-one cloudformation__lambda.deploy-stack-lambda-hook-refuses-a-create-by-its-payload-template-rejected
Issue-Key: cloudformation__lambda.deploy-stack-lambda-hook-payload-empties-the-template-on-delete-and-keeps-the-previous-one|_first_inspected_create#19|AssertionError|assert reasons and all(any(m in (r or "").lower() for m in _DENIED) for r in reasons), (
Issue-Key: cloudformation__lambda.deploy-stack-lambda-hook-refuses-a-create-by-its-payload-template-rejected|_admitted_create#19|AssertionError|assert reasons and all(any(m in (r or "").lower() for m in _DENIED) for r in reasons), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# cloudformation__lambda: 2 causes — a Lambda-backed stack hook's handler is never resolved, so PRE_PROVISION hooks fail with emulator-internal errors instead of the hook's own verdict

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new root causes in CloudFormation's Lambda-backed stack hooks (PRE_PROVISION, hook type ...::...::Hook<id>). Both appear as HOOK_FAILED whose status reason is a Python error from inside the emulator's own invoke of the hook function, not a verdict the hook returned.

Cause 1 of 2: the hook function is invoked with a handler that does not exist, so a hook that should PASS a create by inspecting the payload instead fails.
AWS: a stack hook whose target is a Lambda function is invoked with the hook payload; the hook's reply (PASS/FAIL plus its own message) decides whether the resource operation proceeds, and the hook's status reason is the hook's message. A hook that inspects the payload and allows the create leaves the stack CREATE_COMPLETE with a HOOK_COMPLETE_SUCCEEDED invocation.
Emulator: the invocation ends HOOK_FAILED with the status reason "Handler 'handler' missing on module 'inspect'" — the emulator resolved the hook's handler string against the wrong module (the module name is taken from the hook/payload instead of the function's configured Handler), so the hook code never runs.
Why: every Lambda-backed hook verdict is replaced by an emulator-authored failure; a stack that AWS admits is reported as hook-failed, and no hook message ever reaches DescribeStackEvents.
Fix: the stack-hook invocation path of the cloudformation hooks handler — resolve the target function's configured Handler (module.function) when invoking it, and surface the hook's reply as the invocation status/reason.
Traces: cloudformation__lambda.deploy-stack-lambda-hook-payload-empties-the-template-on-delete-and-keeps-the-previous-one.

Cause 2 of 2: the hook invocation crashes on an absent timeout, so a FAIL verdict is reported with an emulator stack-trace message.
AWS: a hook that refuses a create answers FAIL with its own reason; CloudFormation rolls the stack back to ROLLBACK_COMPLETE and records the hook's reason verbatim.
Emulator: the invocation ends HOOK_FAILED with the status reason "'NoneType' object has no attribute 'timeout' and no __dict__ for setting new attributes" — the hook invoker dereferences a timeout on a context/config object it never built.
Why: the stack does reach ROLLBACK_COMPLETE, but for the wrong reason; a caller cannot distinguish a hook that deliberately refused the template from an emulator fault, and the hook's own message (which is the actionable part) is lost.
Fix: the same stack-hook invoker — it must construct the invocation context/timeout before calling the function and must not leak Python attribute errors into HookStatusReason.
Traces: cloudformation__lambda.deploy-stack-lambda-hook-refuses-a-create-by-its-payload-template-rejected.

## Evidence
Cause 1: AssertionError: the create hook did not pass the payload check: [('CREATE_COMPLETE', [('<HookType>', 'HOOK_FAILED', 'WARN', 'PRE_PROVISION')], ["Handler 'handler' missing on module 'inspect'"])].
Cause 2: AssertionError: the internal template was refused, and not for role propagation: [('ROLLBACK_COMPLETE', [('<HookType>', 'HOOK_FAILED', 'FAIL', 'PRE_PROVISION')], ["'NoneType' object has no attribute 'timeout' and no __dict__ for setting new attributes"])].

## Steps to Reproduce
1. Create a Lambda function implementing a CloudFormation stack hook and register it as a PRE_PROVISION hook with a payload/template-screening handler.
2. Create a stack the hook should admit, then one it should refuse.
3. Read DescribeStackEvents / ListHookResults and compare the hook invocation status and HookStatusReason with the hook's own reply.
