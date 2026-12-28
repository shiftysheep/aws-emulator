Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: e64faf43ad29f361fe52acbaefedcf3d5c3b4045

# ecs__logs__secretsmanager: a container secret with a JSON key selector never reaches the container — the task produces no observable injection

> _Note: this issue was identified against the code base at commit `e64faf43ad29f361fe52acbaefedcf3d5c3b4045`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
Cause 1 of 1: a containerDefinitions secret whose valueFrom carries a Secrets Manager JSON key selector does not produce an observable injection of just that key into the container's environment.
AWS: for a secret referenced as <secret-arn>:<json-key>::, ECS resolves the secret value, parses it as JSON and injects ONLY the named key's value into the container environment variable — the other keys of the same secret are not injected, the whole JSON document is not injected, and a selector naming a key the secret does not contain makes the task fail to start rather than injecting an empty value. (Smithy: ECS Secret.valueFrom / containerDefinitions.secrets; the key-selector form is documented for Secrets Manager — recorded behavior for the per-key outcome.)
Emulator: the check is killed at its 60 s process budget — "the check timed out: its process outlived its 60s budget and was killed". Hypothesis: the check waits for the task to run and for its awslogs stream to carry the probe's exit code / output describing which value was injected; the emulator never runs the container or never delivers the log line, so none of the four graded outcomes (correct key, selector ignored, empty value, whole document) is ever decided.
Why: a client that stores a credential bundle in one secret and injects a single field per container cannot verify the injection at all, and a misresolved selector (whole document or wrong field) would reach the application unnoticed; the task also never signals failure for a missing key.
Fix: the ECS secret-resolution path for containerDefinitions.secrets (Secrets Manager valueFrom with a JSON key selector) in the task runtime, and the awslogs delivery that makes the container's own output readable.
Traces: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

## Evidence
Expected: the task's log stream reporting the probe's success code (only the selected key's value present in the environment variable, the sibling key absent, the whole JSON document not injected) and a start failure for a selector naming a key absent from the secret. Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" — the task/log evidence never materialised and no outcome was graded.

## Steps to Reproduce
1. CreateSecret with a JSON document containing at least two keys (e.g. PASSWORD and USERNAME). 2. Create a log group and RegisterTaskDefinition with an awslogs driver and containerDefinitions[].secrets=[{name: 'PASSWORD', valueFrom: '<secret-arn>:PASSWORD::'}]. 3. RunTask and poll the task's log stream for the probe output describing the injected value — no task output ever appears. 4. Repeat with a selector naming a key absent from the secret and observe the task's start failure.
