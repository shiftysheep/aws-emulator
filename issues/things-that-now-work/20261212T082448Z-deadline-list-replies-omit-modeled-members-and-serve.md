Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-queue-listing-pages-and-membership
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-queue-listing-pages-and-membership deadline-catalog-list-available-metered-products
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|ListQueues|2xx->2xx|$.queues[*]
Issue-Key: deadline|ListAvailableMeteredProducts|2xx->2xx|$.meteredProducts[*]
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: 0d4d4da514457456d9a55e4a0b9dfb8b26bf5114

# deadline list replies omit modeled members and serve a wrong metered-product catalog

> _Note: this issue was identified against the code base at commit `0d4d4da514457456d9a55e4a0b9dfb8b26bf5114`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListQueues

## Description
Three failing clusters on deadline list/catalog read paths. They share one fault: the list serializers project a response element that is not the element AWS serves - members the recorded reply carries are dropped, and the one list whose contents the service itself owns (the metered-product catalog) is populated with a different data set. All three causes must be closed; each has its own fixture/step below.

Cause 1 of 3: ListQueues drops `arn` and `updatedBy` from every queue summary.
AWS: Smithy com.amazonaws.deadline#ListQueues (GET /2023-10-12/farms/{farmId}/queues, modeled success 200) returns `queues`, a required QueueSummaries list of QueueSummary. QueueSummary models farmId, queueId, displayName, status, defaultBudgetAction, createdAt, createdBy as @required and blockedReason, updatedAt, updatedBy as optional (createdAt/updatedAt are timestamps with @timestampFormat date-time). For `arn`: recorded behavior only - the model does not declare it on QueueSummary, but the recorded AWS reply carries it on every element, built as arn:<partition>:deadline:<region>:<accountId>:farm/<farmId>/queue/<queueId>. Fixed parts of that value are the 'arn:<partition>:deadline:' prefix and the 'farm/' and 'queue/' segment names; partition, region, account id and the two ids come from the request and the emulator's state (the recordings' us-west-2 / 000000000000 and the concrete farm/queue ids are NOT requirements). The recorded reply for a never-updated queue also serializes `updatedBy` explicitly as null rather than omitting the key.
Emulator: each element of `queues` carries farmId, queueId, displayName, status, defaultBudgetAction, createdAt and createdBy and nothing else - `arn` is absent (key not present) and `updatedBy` is absent instead of null. Status matched (200); the divergence is entirely in the body.
Why: a client that lists queues and then tags, shares, or writes an IAM/RAM policy against one takes the ARN straight from the summary; here there is none, so list-then-act code cannot name the resource it just read, and the shape of the summary differs from the one every AWS SDK model/console expects.
Fix: the ListQueues handler's output assembly / QueueSummary serializer in the deadline service crate - one shared arn() over (partition, region, account, farmId, queueId) emitted per element, and null-valued optional members serialized rather than skipped.
Traces: deadline-queue-listing-pages-and-membership#task#4 (same cluster also covers task#7).

Cause 2 of 3: the paged ListQueues read shows the identical omission on both elements of a two-queue page, so the fault is per-element and not confined to single-element replies.
AWS: as Cause 1 - every QueueSummary in the page carries its own `arn` (arn:<partition>:deadline:<region>:<account>:farm/<farmId>/queue/<queueId>) and an explicit `updatedBy` (null when the queue was never updated).
Emulator: both queues[0] and queues[1] are returned without `arn` and without `updatedBy`, with every other asserted member matching.
Why: paging clients hit the same breakage on every page, not just on the first element.
Fix: same component as Cause 1 (the per-element QueueSummary projection, not a special case in the single-result path).
Traces: deadline-queue-listing-pages-and-membership#task#5.

Cause 3 of 3: ListAvailableMeteredProducts serves a different catalog than the service's.
AWS: Smithy com.amazonaws.deadline#ListAvailableMeteredProducts (GET /2023-10-12/metered-products, modeled success 200) returns `meteredProducts`, a required MeteredProductSummaryList of MeteredProductSummary with all four members @required: productId (@pattern ^[0-9a-z]{1,32}-[.0-9a-z]{1,32}$), family (@length 1..64), vendor (@length 1..64) and port (integer @range 1024..65535). The catalog contents are the service's own data, so: recorded behavior only - the recorded reply is a single page of at least 37 entries whose productIds are version-precise (e.g. arnold-7.1, arnold-7.2, arnold-7.3, arnold-7.4; houdini-20.0, houdini-20.5, houdini-21.0, houdini-22.0; maya-2027), whose `port` is the vendor's license-server port for the family and constant across that family's versions (the arnold entries are all 2701, the houdini entries all 1715, the autodesk maya/3dsmax entries 2702), and whose element order is not productId-sorted (maya-2027 precedes arnold-7.1 in the recording).
Emulator: it returns a shorter, differently-populated, productId-sorted catalog whose ids are version-coarse and whose family ports disagree - arnold-7 (not arnold-7.<minor>) on port 5056 where the recorded arnold entries use 2701, cinema4d-2024/cinema4d-2025 on port 5057, redshift-3.5 on 5054, houdini-20 (not houdini-20.0/20.5/21.0/22.0). Every element from index 9 through index 36 diverges and the recorded tail has no counterpart at all, so the emulator's list is both shorter and misaligned. Status matched (200).
Why: ListAvailableMeteredProducts is how a client discovers which products it may attach to a license endpoint via PutMeteredProduct; a client that looks up a product it legitimately licenses (any arnold-7.<minor> or houdini-2x.<minor>) does not find it, and a client that configures a license-server port from the `port` field points its renderer at the wrong port, so the metered-licensing flow cannot be exercised against the emulator at all.
Fix: the seeded metered-product catalog data behind the deadline service's state (the product table: ids, per-family vendor ports, and the catalog's recorded order) plus the ListAvailableMeteredProducts handler that pages over it.
Traces: deadline-catalog-list-available-metered-products#task#1.

Related open issues that do NOT cover these clusters (the replay reports all three unowned, so they are filed here): '20261209T202154Z-deadline-resource-responses-omit-the-arn-member-entirely.md' owns the arn omission for the CreateQueue/CreateFarm/CreateFleet/CreateBudget/ListBudgets/ListFleets/worker families and carries no ListQueues replay key; '20261211T084855Z-deadline-getfleet-and-getqueue-read-replies-omit-the.md' owns the single-resource GetQueue read. Fixing one shared arn() emission will also close Causes 1-2 here, but each cause above must be re-replayed against the fixture/step named with it, and Cause 3 is unrelated to the ARN work.

## Evidence
Cause 1 - deadline-queue-listing-pages-and-membership#task#4 (ListQueues, expected 200, got 200): $.queues[0] mismatched as a whole - expected {farmId, queueId, displayName, status: 'IDLE', defaultBudgetAction, createdAt, createdBy, updatedBy: null, arn: <queue ARN>}, got {farmId, queueId, displayName, status: 'IDLE', defaultBudgetAction: 'NONE', createdAt, createdBy} with no `arn` and no `updatedBy` key. Cluster also covers task#7.
Cause 2 - deadline-queue-listing-pages-and-membership#task#5 (ListQueues, 200 vs 200): both $.queues[0] and $.queues[1] diverge the same way - expected each element to carry arn 'arn:<partition>:deadline:<region>:<account>:farm/<farmId>/queue/<queueId>' and 'updatedBy': null; got both elements with every other member equal and both keys absent.
Cause 3 - deadline-catalog-list-available-metered-products#task#1 (ListAvailableMeteredProducts, 200 vs 200): elements 9 through 36 all diverge. Examples from the diff: $.meteredProducts[9] expected {'productId': 'maya-2027', 'family': 'product-maya', 'vendor': 'autodesk', 'port': 2702}, got {'productId': '3dsmax-2024', 'family': 'product-3dsmax', 'vendor': 'autodesk', 'port': 2702}; [11] expected {'productId': 'arnold-7.2', 'family': 'product-arnold', 'vendor': 'autodesk', 'port': 2701}, got {'productId': 'arnold-7', 'family': 'product-arnold', 'vendor': 'autodesk', 'port': 5056}; [12] expected {'productId': 'arnold-7.3', ..., 'port': 2701}, got {'productId': 'cinema4d-2024', 'family': 'product-cinema4d', 'vendor': 'maxon', 'port': 5057}; [15] expected {'productId': 'houdini-20.0', 'family': 'product-houdini', 'vendor': 'sidefx', 'port': 1715}, got {'productId': 'houdini-20', ...}; [17] expected {'productId': 'houdini-21.0', ...}, got {'productId': 'redshift-3.5', 'family': 'product-redshift', 'vendor': 'maxon', 'port': 5054}. Recorded indices run to at least [36] with no emulator counterpart.
In all three clusters the HTTP status matched (200) and no error was involved.

## Steps to Reproduce
Boot the emulator and replay the two fixtures named above.
Cause 1: CreateFarm -> CreateQueue -> ListQueues on that farm: the single returned summary has no `arn` and no `updatedBy` key, while every other member matches.
Cause 2: CreateFarm -> CreateQueue (qa) -> CreateQueue (qb, defaultBudgetAction STOP_SCHEDULING_AND_COMPLETE_TASKS) -> ListQueues: both page elements are returned without `arn` and without `updatedBy`.
Cause 3: GET /2023-10-12/metered-products (ListAvailableMeteredProducts, no farm or setup required): compare the returned catalog to the recorded one - the emulator returns fewer entries, version-coarse productIds (arnold-7, houdini-20 instead of arnold-7.1..7.4 and houdini-20.0/20.5/21.0/22.0), per-family ports that disagree with the recorded ones (arnold at 5056 instead of 2701) and a productId-sorted order the recording does not use.
