Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecr__ecs.ecr-scan-finding-without-rule-target-not-delivered
Issue-Key: cloudwatch__ecr__ecs.ecr-scan-finding-without-rule-target-not-delivered|_poll_for_event#15|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=remaining)
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: ed5feeabcdb6b44b239ae44a10b9e1bde2a71cf5

# cloudwatch__ecr__ecs: no 'ECR Image Scan' event ever reaches an EventBridge rule's SQS target after a scanOnPush push, so the target-wiring differential hangs to its budget (1 cause)

> _Note: this issue was identified against the code base at commit `ed5feeabcdb6b44b239ae44a10b9e1bde2a71cf5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutImage

## Description
Cause 1 of 1: pushing an image into a repository whose imageScanningConfiguration.scanOnPush is true produces no `ECR Image Scan` event on the account's default EventBridge bus (or, if one is produced, it never reaches a matching ENABLED rule's SQS target), so the whole scan-event delivery path — both the negative half (a matching rule with NO target delivers nothing) and the positive control (wiring that same rule to the queue then delivers) — is unobservable and the check reaches no verdict.

Failing check ids for this cause: cloudwatch__ecr__ecs.ecr-scan-finding-without-rule-target-not-delivered.

AWS: recorded behavior only for the eventing itself — the ECR Smithy model describes the scan state but not event publication (Smithy: ImageScanningConfiguration.scanOnPush (boolean, default false) "images will be scanned after being pushed"; ImageScanStatus{status: ScanStatus enum IN_PROGRESS|COMPLETE|FAILED|UNSUPPORTED_IMAGE|..., description}). The requirement therefore comes from the recording and documented ECR behavior: when a push into a scanOnPush repository finishes scanning, ECR publishes one event onto the DEFAULT EventBridge bus with `source` = "aws.ecr", `detail-type` = "ECR Image Scan", and a `detail` object carrying at least `repository-name` (the repository from the request), `image-digest` (the digest PutImage returned for that image) and `scan-status` (the terminal ScanStatus value for that image — for a synthetic, non-analyzable image pushed through the raw layer-upload API the recording shows the deterministic terminal value FAILED). An ENABLED rule whose pattern matches source + detail-type + detail.repository-name but has NO target attached delivers nothing; attaching an SQS target to that same rule (with a queue policy allowing events.amazonaws.com sqs:SendMessage from the rule ARN) then delivers the full event envelope as the SQS message body for the next push. Both halves of that differential are AWS-observable.

Emulator: neither half is observable. The check creates the scanOnPush repository, creates the SQS queue, PutRule's the matching pattern, confirms ListTargetsByRule returns [] (that part answers correctly), pushes the first image via InitiateLayerUpload/UploadLayerPart/CompleteLayerUpload/PutImage, and then polls the queue; it is killed by the harness at its budget — 'Error: Check timed out after 60.0s' — having never observed any `ECR Image Scan` body, so it never reaches the positive control (PutTargets with the queue, ListTargetsByRule == 1 target, second push, `assert delivered is not None, "scan-complete event never delivered after wiring the target"`, then the assertions on detail.scan-status and detail.repository-name). The emulator produces no verdict at all here, not a wrong one: a never-published scan event and a correctly-withheld one are indistinguishable.

Why: a client that reacts to image scanning through EventBridge — scan-result notifiers, SQS/Lambda consumers of `ECR Image Scan`, deployment gates keyed on detail.scan-status or detail.finding-severity-counts — sees an ECR that scans images silently. Event-driven code that is correct against AWS never fires, and because the negative half is equally unobservable the emulator cannot be used to prove a rule's target wiring or event pattern is correctly scoped either.

Fix: the ECR image-scan state machine (the component that settles an image's scan status after a scanOnPush push) must publish an aws.ecr `ECR Image Scan` event onto the default EventBridge bus with repository-name/image-digest/scan-status in `detail`; and the default-bus rule-matching plus SQS target-delivery path must accept and deliver aws.ecr events, including pattern matching on detail.repository-name. Note the open issues 20261206T030147Z-cloudwatch-ecr-ecs-no-ecs-task-state-change.md (the identical defect for aws.ecs `ECS Task State Change`, a different producer and a different check) and 20261024T014332Z-ecr-asynchronous-effects-never-occur-and-several-enforcement.md (ECR async effects, whose cause 7 is DescribeImageScanFindings being a stub — a read path, not event publication); neither carries this check's replay key.

Traces: cloudwatch__ecr__ecs.ecr-scan-finding-without-rule-target-not-delivered (negative no-target delivery plus the wired-target positive control).

## Evidence
Expected (AWS): with repository R created with imageScanningConfiguration={"scanOnPush": true} and an ENABLED rule {"source":["aws.ecr"],"detail-type":["ECR Image Scan"],"detail":{"repository-name":[R]}} that has no targets, a push of image A delivers nothing to the queue; after SetQueueAttributes grants events.amazonaws.com sqs:SendMessage on the queue ARN (Condition ArnEquals aws:SourceArn = the rule ARN) and PutTargets attaches the queue, a push of image B delivers an SQS body with source="aws.ecr", detail-type="ECR Image Scan", detail.repository-name = R, detail.image-digest = the digest PutImage returned for B, and detail.scan-status = the terminal scan status (FAILED for this synthetic single-layer image).

Actual (emulator): no message with detail-type=="ECR Image Scan" is ever received for the first push, and the check is terminated by the harness before the positive control: 'Error: Check timed out after 60.0s'. The assertions `assert delivered is not None, "scan-complete event never delivered after wiring the target"`, `assert delivered["detail"]["scan-status"] == "FAILED"` and `assert delivered["detail"]["repository-name"] == repo_name` are never reached. (Repository names, queue URLs, rule names, image digests and ARNs in any single run are per-run values and are not part of the requirement; the fixed parts are source="aws.ecr", detail-type="ECR Image Scan" and the detail members repository-name/image-digest/scan-status.)

## Steps to Reproduce
1. ecr.CreateRepository(repositoryName=R, imageScanningConfiguration={"scanOnPush": true}).
2. sqs.CreateQueue(QueueName=Q) and read its QueueArn via sqs.GetQueueAttributes.
3. events.PutRule(Name=N, State="ENABLED", EventPattern={"source":["aws.ecr"],"detail-type":["ECR Image Scan"],"detail":{"repository-name":[R]}}); confirm events.ListTargetsByRule(Rule=N)["Targets"] == [].
4. Push a minimal single-layer image to R with InitiateLayerUpload/UploadLayerPart/CompleteLayerUpload for the config and layer blobs, then ecr.PutImage(repositoryName=R, imageManifest=<docker v2 manifest>, imageTag="no-target"); note the returned image.imageId.imageDigest.
5. Poll sqs.ReceiveMessage(QueueUrl=Q) for a body with detail-type=="ECR Image Scan" and detail.image-digest == that digest — expect none (rule has no target).
6. sqs.SetQueueAttributes(Policy allowing events.amazonaws.com sqs:SendMessage on the queue ARN with Condition ArnEquals aws:SourceArn = the rule ARN) and events.PutTargets(Rule=N, Targets=[{Id:"t1", Arn:<queue arn>}]); confirm ListTargetsByRule returns exactly one target.
7. Push a second, distinct image to R (tag "with-target") and poll the queue again: observe that no `ECR Image Scan` event is ever delivered, and that detail.scan-status / detail.repository-name can therefore never be read.
