Issue-Source: trace-sweep-divergence
Issue-Trace: sqs-batch-send-receive-delete-and-purge
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sqs-batch-send-receive-delete-and-purge sqs-create-queue-existing-name-attribute-tag-and-policy-comparison sqs-create-queue-policy-eight-actions-in-a-statement sqs-create-queue-tags-member-validation sqs-fifo-queue-type-immutability-and-suffix-rules sqs-queue-create-url-shape sqs-queue-explicit-default-attributes-read-back sqs-queue-tag-change-and-remove-last sqs-queue-tags-and-permissions-management sqs-receive-message-drops-names-outside-the-system-attribute-set sqs-send-message-string-attribute-control-characters sqs-single-message-round-trip sqs-dead-letter-queue-and-message-move sqs-dead-letter-queue-configuration sqs-dead-letter-queue-redrive-configuration sqs-fifo-dead-letter-move-attributes-and-standard-redrive sqs-list-dead-letter-source-queues-rejects-non-numeric-account-address sqs-queue-attribute-edges-stale-handle-batch-limit-and-dedup sqs-redrive-allow-policy-permission-forms-and-refusals sqs-list-queues-agent-shape-and-pagination sqs-list-queues-name-order-paging-and-max-results-bounds sqs-queue-lifecycle-core sqs-refarch-s3ev-queue-lookup-mistakes sqs-queue-lifecycle-basic sqs-queue-lifecycle-crud
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs|CreateQueue|2xx->2xx|$.QueueUrl
Issue-Key: sqs|ListDeadLetterSourceQueues|2xx->2xx|$.queueUrls[*]
Issue-Key: sqs|ListQueues|2xx->2xx|$.QueueUrls[*]
Issue-Key: sqs|GetQueueUrl|2xx->2xx|$.QueueUrl
Issue-Key: sqs|CreateQueue|4xx->2xx|$.QueueUrl
Issue-Key: sqs|GetQueueUrl|4xx->2xx|$.QueueUrl
Issue-Related: 20261229T113334Z-sqs-queue-policy-limits-and-stored-policy-document.md
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: ca91f98c2430616c5f603e2c16977111a96e2244

# sqs queue URLs announce an authority the emulator does not serve

> _Note: this issue was identified against the code base at commit `ca91f98c2430616c5f603e2c16977111a96e2244`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateQueue

## Description
Every SQS operation that hands a queue URL back to the caller builds that URL over a synthesized authority of the form `sqs.<region>.localhost:<port>` instead of the authority the request was received on, so the URL the emulator publishes is not an address the emulator answers on. Replay grades all nine clusters below `host_not_own` — the host in the value is not one the serving endpoint owns. 9 causes, all on the queue-URL rendering path shared by CreateQueue, GetQueueUrl, ListQueues and ListDeadLetterSourceQueues.

Cause 1 of 9 — CreateQueue's QueueUrl.
AWS: Smithy: CreateQueue output member `QueueUrl` (target String, no constraints); recorded behavior only for its form. AWS returns the queue URL over the SERVICE ENDPOINT THE REQUEST WAS ADDRESSED TO (in the recording `https://sqs.us-west-2.amazonaws.com/<accountId>/<queueName>`), i.e. scheme + the authority the client just spoke to + `/<accountId>/<queueName>`. The requirement is structural: the authority is the one the caller reached and can reach again; only the account id and queue name come from the request/state. A host or port from any one recording is not part of the requirement.
Emulator: answers HTTP 200 with a QueueUrl whose authority is `sqs.<region>.localhost:<port>` — a name the emulator does not answer on (its health endpoint and data listener accept on the loopback authority the request arrived on). Replay verdict `host_not_own` on `$.QueueUrl`.
Why: every SQS client takes the QueueUrl straight out of CreateQueue and uses it as the endpoint for SendMessage / ReceiveMessage / DeleteQueue. A URL on an authority the emulator does not serve cannot be dialled, so the very first follow-up call from a client that honours the returned URL (rather than re-deriving one from its configured endpoint) fails to connect instead of reaching the queue that was just created.
Fix: the queue-URL builder in the sqs service crate (the helper CreateQueue's handler calls to render `QueueUrl`) — derive the authority from the request's Host/forwarded authority rather than synthesizing `sqs.<region>.<suffix>`.
Traces: sqs-batch-send-receive-delete-and-purge#setup#1 (cluster of 18: also sqs-create-queue-existing-name-attribute-tag-and-policy-comparison#task#3/#4/#5/#7/#9/#12/#14, sqs-create-queue-policy-eight-actions-in-a-statement#task#3, sqs-create-queue-tags-member-validation#task#5, sqs-fifo-queue-type-immutability-and-suffix-rules#task#8, sqs-queue-create-url-shape#task#1, sqs-queue-explicit-default-attributes-read-back#task#1, sqs-queue-tag-change-and-remove-last#task#1, sqs-queue-tags-and-permissions-management#setup#1, sqs-receive-message-drops-names-outside-the-system-attribute-set#setup#1, sqs-send-message-string-attribute-control-characters#setup#1, sqs-single-message-round-trip#setup#1).

Cause 2 of 9 — GetQueueUrl's QueueUrl.
AWS: Smithy: GetQueueUrl output member `QueueUrl` (String). Recorded behavior only: the resolved URL is rendered over the endpoint the GetQueueUrl request was addressed to, so a name lookup always yields a dialable address.
Emulator: same synthesized `sqs.<region>.localhost:<port>` authority; replay verdict `host_not_own` on `$.QueueUrl` with status 200 on both sides.
Why: GetQueueUrl exists precisely so a client holding only a queue NAME can obtain an address to call; the address returned is unreachable, so name-based discovery cannot be followed by any data-plane call.
Fix: same queue-URL builder, called from GetQueueUrl's handler.
Traces: sqs-queue-create-url-shape#task#2 (cluster of 5: also sqs-queue-lifecycle-basic#task#5, sqs-queue-lifecycle-core#task#2, sqs-queue-lifecycle-crud#task#2, sqs-refarch-s3ev-queue-lookup-mistakes#task#6).

Cause 3 of 9 — ListQueues QueueUrls, single-entry page.
AWS: Smithy: ListQueues output member `QueueUrls` (list of String, paginated with NextToken/MaxResults). Recorded behavior only: every entry is rendered over the endpoint the list request was addressed to.
Emulator: each entry carries the synthesized authority; replay verdict `host_not_own` on `$.QueueUrls[0]`.
Why: an inventory/reconciliation client that lists queues and then calls each URL cannot reach any of them.
Fix: same queue-URL builder, applied per entry in ListQueues' serializer.
Traces: sqs-list-queues-name-order-paging-and-max-results-bounds#task#7 (cluster of 3: also sqs-queue-lifecycle-core#task#5, sqs-refarch-s3ev-queue-lookup-mistakes#task#5).

Cause 4 of 9 — ListQueues QueueUrls, two-entry page.
AWS: as cause 3.
Emulator: `host_not_own` on `$.QueueUrls[0]` and `$.QueueUrls[1]`.
Why: as cause 3; listed with the same defect on every element of the page, so no element of a multi-entry page is usable.
Fix: as cause 3 (same serializer path; listed separately because replay clusters it as its own key).
Traces: sqs-list-queues-agent-shape-and-pagination#task#4 (cluster of 2: also sqs-list-queues-name-order-paging-and-max-results-bounds#task#6).

Cause 5 of 9 — ListQueues QueueUrls, three-entry page.
AWS: as cause 3.
Emulator: `host_not_own` on `$.QueueUrls[0]`, `[1]` and `[2]`.
Why: as cause 3, across the whole page returned under MaxResults paging.
Fix: as cause 3.
Traces: sqs-list-queues-agent-shape-and-pagination#task#5 (cluster of 7: also sqs-list-queues-agent-shape-and-pagination#task#6, sqs-list-queues-name-order-paging-and-max-results-bounds#task#4/#5/#9/#13/#14).

Cause 6 of 9 — ListDeadLetterSourceQueues queueUrls, single entry.
AWS: Smithy: ListDeadLetterSourceQueues output member `queueUrls` (required list of String, paginated). Recorded behavior only: entries are rendered over the endpoint the request was addressed to, exactly as ListQueues does.
Emulator: `host_not_own` on `$.queueUrls[0]`.
Why: a redrive audit that walks from a dead-letter queue back to its source queues gets addresses it cannot call, so it cannot read or drain the sources it just discovered.
Fix: same queue-URL builder, applied per entry in ListDeadLetterSourceQueues' serializer.
Traces: sqs-dead-letter-queue-and-message-move#task#6 (cluster of 7: also sqs-dead-letter-queue-configuration#task#6, sqs-dead-letter-queue-redrive-configuration#task#7, sqs-fifo-dead-letter-move-attributes-and-standard-redrive#task#13, sqs-list-dead-letter-source-queues-rejects-non-numeric-account-address#task#4, sqs-queue-attribute-edges-stale-handle-batch-limit-and-dedup#task#13, sqs-redrive-allow-policy-permission-forms-and-refusals#task#18).

Cause 7 of 9 — ListDeadLetterSourceQueues queueUrls, two entries.
AWS: as cause 6.
Emulator: `host_not_own` on `$.queueUrls[0]` and `$.queueUrls[1]`.
Why: as cause 6, for every element of a multi-source page.
Fix: as cause 6.
Traces: sqs-redrive-allow-policy-permission-forms-and-refusals#task#19.

Cause 8 of 9 — the QueueUrl CreateQueue returns on the over-limit-policy create is likewise on the unserved authority.
AWS: this CreateQueue is refused (HTTP 400, InvalidParameterValue) and returns NO QueueUrl at all.
Emulator: answers 200 and the QueueUrl it wrongly returns also carries the synthesized `sqs.<region>.localhost:<port>` authority (`$.QueueUrl: host_not_own`, expected None).
Why: the unserved-authority defect is present on every code path that renders a queue URL, including the one that should not have rendered one. NOTE for the fixer: the status/`__type`/message half of this step (400 InvalidParameterValue vs 200) is a DIFFERENT, already-open defect owned by `20261229T113334Z-sqs-queue-policy-limits-and-stored-policy-document.md` (its causes 1 and 3); only the `$.QueueUrl` authority is claimed here, and this step will not replay clean until that issue is fixed too.
Fix: the queue-URL builder (cause 1). No separate change expected.
Traces: sqs-create-queue-policy-eight-actions-in-a-statement#task#1.

Cause 9 of 9 — the QueueUrl GetQueueUrl returns for that same queue is on the unserved authority.
AWS: this GetQueueUrl is refused HTTP 400 QueueDoesNotExist and returns no QueueUrl.
Emulator: answers 200 with a QueueUrl on the synthesized authority (`$.QueueUrl: host_not_own`, expected None).
Why: as cause 8. Its status/error half is also owned by `20261229T113334Z-sqs-queue-policy-limits-and-stored-policy-document.md` (cause 3); only the authority is claimed here.
Fix: the queue-URL builder (cause 1). No separate change expected.
Traces: sqs-create-queue-policy-eight-actions-in-a-statement#task#2.

Related but NOT covering these: `20261231T203651Z-cloudformation-liststackresources-renders-an-aws-sqs-queue-physicalresourceid.md` (open) reports the same unserved sqs authority in a CloudFormation PhysicalResourceId, not in SQS's own responses; `20261109T191027Z-sqs-queue-url-addressing-diverges-from-aws-createqueue.md` and `20261229T125556Z-sqs-8-causes-invalidaddress-names-the-public-endpoint.md` are RESOLVED and therefore own none of these replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true, /__admin/health 200, data listener accepting; 1185 steps, 122 mismatched, score 89.6%). All nine clusters carry verdict `mismatch` with the host-ownership verdict `host_not_own` on the queue-URL member:

Cause 1 — sqs-batch-send-receive-delete-and-purge#setup#1 CreateQueue, status 200 both:
  $.QueueUrl: host_not_own (expected 'https://sqs.us-west-2.amazonaws.com/000000000000/<queue-name>', got 'https://sqs.us-west-2.localhost:<port>/000000000000/<queue-name>')  [18 affected steps]
Cause 2 — sqs-queue-create-url-shape#task#2 GetQueueUrl, status 200 both: $.QueueUrl: host_not_own  [5 affected steps]
Cause 3 — sqs-list-queues-name-order-paging-and-max-results-bounds#task#7 ListQueues: $.QueueUrls[0]: host_not_own  [3 affected steps]
Cause 4 — sqs-list-queues-agent-shape-and-pagination#task#4 ListQueues: $.QueueUrls[0], $.QueueUrls[1]: host_not_own  [2 affected steps]
Cause 5 — sqs-list-queues-agent-shape-and-pagination#task#5 ListQueues: $.QueueUrls[0..2]: host_not_own  [7 affected steps]
Cause 6 — sqs-dead-letter-queue-and-message-move#task#6 ListDeadLetterSourceQueues: $.queueUrls[0]: host_not_own  [7 affected steps]
Cause 7 — sqs-redrive-allow-policy-permission-forms-and-refusals#task#19 ListDeadLetterSourceQueues: $.queueUrls[0], $.queueUrls[1]: host_not_own  [1 affected step]
Cause 8 — sqs-create-queue-policy-eight-actions-in-a-statement#task#1 CreateQueue: $.QueueUrl: host_not_own (expected None, got 'https://sqs.us-west-2.localhost:<port>/000000000000/<queue-name>'); same step also diverges status 400->200 (owned elsewhere)
Cause 9 — sqs-create-queue-policy-eight-actions-in-a-statement#task#2 GetQueueUrl: $.QueueUrl: host_not_own (expected None); same step also diverges status 400->200 (owned elsewhere)

The authority the emulator publishes (`sqs.<region>.localhost:<port>`) is not the authority it is reached on, which is what the `host_not_own` verdict records; the concrete host and port differ per environment and are not themselves the requirement.

Model basis (services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json): CreateQueue -> {QueueUrl: String}; GetQueueUrl -> {QueueUrl: String}; ListQueues -> {QueueUrls: QueueUrlList, NextToken}; ListDeadLetterSourceQueues -> {queueUrls: QueueUrlList (required), NextToken}. No trait constrains the URL form, so the authority requirement is recorded behavior only.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from that checkout.
2. replay_wire_corpus() over trace set simparity-wire-aws-v1.
3. Cause 1: fixture sqs-batch-send-receive-delete-and-purge, step setup#1 — CreateQueue; read $.QueueUrl and compare its authority to the authority the request was sent to (and to the authority the emulator's data listener actually accepts on).
4. Cause 2: fixture sqs-queue-create-url-shape, step task#2 — GetQueueUrl for the name created in task#1; read $.QueueUrl.
5. Causes 3-5: fixtures sqs-list-queues-name-order-paging-and-max-results-bounds step task#7 and sqs-list-queues-agent-shape-and-pagination steps task#4 and task#5 — ListQueues; read each element of $.QueueUrls.
6. Causes 6-7: fixtures sqs-dead-letter-queue-and-message-move step task#6 and sqs-redrive-allow-policy-permission-forms-and-refusals step task#19 — ListDeadLetterSourceQueues; read each element of $.queueUrls.
7. Causes 8-9: fixture sqs-create-queue-policy-eight-actions-in-a-statement steps task#1 and task#2 — read $.QueueUrl on the (wrongly) 200 responses; the authority is the part claimed here.
8. In every case, attempt to connect to the authority returned: it is not the authority the emulator serves.
