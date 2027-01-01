Issue-Source: trace-sweep-divergence
Issue-Trace: fsx-absent-subresource-guards
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: fsx-absent-subresource-guards
Issue-Shape-Id: com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Key: fsx|DescribeFileCaches|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Trace-Services: com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Commit: cc4502b1b7b55d2d4d7bef811dc2a145e7f4637e

# fsx DescribeFileCaches returns the generic FileCacheNotFound doc text instead of naming the missing cache id

> _Note: this issue was identified against the code base at commit `cc4502b1b7b55d2d4d7bef811dc2a145e7f4637e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeFileCaches

## Description
Cause 1 of 1 — DescribeFileCaches on an absent cache id answers with the FileCacheNotFound shape's documentation sentence rather than AWS's per-id error message.

AWS: Smithy: DescribeFileCaches errors = BadRequest, FileCacheNotFound, InternalServerError; FileCacheNotFound is a client error at HTTP 400 with a single Message member (ErrorMessage, @length 1..256) and the shape doc 'No caches were found based upon supplied parameters.' Recorded behavior: HTTP 400, __type 'FileCacheNotFound', Message "The cache with cache ID '<FileCacheId>' does not exist." The fixed text is "The cache with cache ID '" ... "' does not exist."; the only variable part is the cache id, copied from the request's FileCacheIds entry that could not be resolved in state (fc-0b58e2d174c3a96f0 in this recording).

Emulator: correct status (400) and correct error code (FileCacheNotFound), but Message 'No caches were found based upon supplied parameters' — the shape's doc string, reused verbatim as the runtime message. It is generic, names no id, and is not even punctuated as AWS's is.

Why: the error message is part of the contract. A caller describing several ids, or logging the failure for an operator, gets no indication of WHICH cache id was missing, so it cannot attribute the failure; anything asserting on or parsing the AWS message text fails against the emulator. It also indicates a general pattern — error shape documentation being emitted as the error message — that will mis-word every other not-found message built the same way.

Fix: the DescribeFileCaches handler's not-found path (the state lookup that raises FileCacheNotFound), which must format the message from the unresolved FileCacheIds entry instead of emitting a constant derived from the shape's documentation.

Traces: fsx-absent-subresource-guards#task#4.

Not covered by any open issue: the open fsx DescribeStorageVirtualMachines issue is an unimplemented-stub item for a different operation, and the other open fsx-touching issues are cloudformation, service-quotas and backup items.

## Evidence
Fixture fsx-absent-subresource-guards, step task#4, service fsx, operation DescribeFileCaches.
Expected: HTTP 400, $.__type 'FileCacheNotFound', $.Message "The cache with cache ID 'fc-0b58e2d174c3a96f0' does not exist."
Actual:   HTTP 400, $.__type 'FileCacheNotFound', $.Message 'No caches were found based upon supplied parameters'
Divergence detail: $.Message value_mismatch; status and __type matched.
Model basis (services/service-com-amazonaws-fsx-awssimbaapiservice-v20180301/smithy-model/com-amazonaws-fsx-awssimbaapiservice-v20180301.json): FileCacheNotFound = structure, client error, httpError 400, members {Message: ErrorMessage @length(1,256)}, doc 'No caches were found based upon supplied parameters.' — the emulator is emitting that doc text (minus the period) as the wire Message.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture fsx-absent-subresource-guards and inspect step task#4.
3. Directly: POST fsx DescribeFileCaches with FileCacheIds = [<a cache id that was never created, e.g. fc-0b58e2d174c3a96f0>].
4. Expect HTTP 400 with __type 'FileCacheNotFound' and Message "The cache with cache ID '<that id>' does not exist."; the emulator instead returns Message 'No caches were found based upon supplied parameters'.
5. Re-replay fsx-absent-subresource-guards#task#4 after the fix.
