Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: memorydb__s3.create-cluster-seed-arn-in-absent-bucket-rejected memorydb__s3.create-cluster-seed-arn-naming-only-a-bucket-rejected memorydb__s3.create-cluster-seed-arn-to-absent-s3-object-rejected memorydb__s3.create-cluster-seed-arns-with-one-absent-object-rejected memorydb__s3.s3-rdb-seed-keys-served-and-refused-outside-acl-key-pattern
Issue-Key: memorydb__s3.create-cluster-seed-arn-in-absent-bucket-rejected|run#17|AssertionError|assert got == absent, f"a seed ARN in a missing bucket gave {got!r}, expected {absent!r}"
Issue-Key: memorydb__s3.create-cluster-seed-arn-naming-only-a-bucket-rejected|_create_refused#31|AssertionError|raise AssertionError(f"CreateCluster went through with status {out['Cluster']['Status']!r}")
Issue-Key: memorydb__s3.create-cluster-seed-arn-to-absent-s3-object-rejected|run#22|AssertionError|assert got == missing, f"a seed ARN to a missing object gave {got!r}, expected {missing!r}"
Issue-Key: memorydb__s3.create-cluster-seed-arns-with-one-absent-object-rejected|run#21|AssertionError|assert got == missing(second), f"[present, absent] gave {got!r}, expected {missing(second)!r}"
Issue-Key: memorydb__s3.s3-rdb-seed-keys-served-and-refused-outside-acl-key-pattern|run#40|AssertionError|assert not wrong, f"seeded cluster answered differently: {wrong!r}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.memorydb#AmazonMemoryDB com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# MemoryDB CreateCluster validates the ACL before the S3 seed ARN, accepts a bucket-only ARN, and never loads the RDB seed

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Three net-new root causes in the MemoryDB S3 RDB seed path.

Cause 1 of 3: an unreachable S3 seed object is reported as a missing ACL.
AWS: CreateCluster validates SnapshotArns/the S3 seed location before (or independently of) the ACL lookup and refuses an unreadable seed with ('InvalidParameterValueException', 'Object or bucket does not exist for S3 object: <bucket>/<key>') — fixed text with the bucket/key taken from the request. This holds when the bucket is absent, when the object is absent, and when one entry of a multi-ARN list is absent (the message names the absent one).
Emulator: all three cases answer ('ACLNotFoundFault', 'ACL <acl name> not found') — the ACL lookup runs first and masks the seed error.
Why: the client is told to fix an ACL that is fine while the real fault (a wrong bucket or key) is never reported; error-code branching on InvalidParameterValueException never fires.
Fix: the CreateCluster handler's validation order and the seed-location check.
Traces: memorydb__s3.create-cluster-seed-arn-in-absent-bucket-rejected, memorydb__s3.create-cluster-seed-arn-to-absent-s3-object-rejected, memorydb__s3.create-cluster-seed-arns-with-one-absent-object-rejected.

Cause 2 of 3: a seed ARN that names only a bucket (no object key) is accepted.
AWS: a seed ARN without an object key is refused with a 400 InvalidParameterValueException naming the malformed ARN.
Emulator: CreateCluster proceeds and the cluster reports status 'creating'.
Why: a malformed seed silently produces an empty cluster instead of an error at create time.
Fix: the same seed-location validation — require an object key in the ARN.
Traces: memorydb__s3.create-cluster-seed-arn-naming-only-a-bucket-rejected.

Cause 3 of 3: the RDB seed is never loaded into the cluster.
AWS: a cluster created from an RDB seed serves the keys the file holds, with their types and TTLs (GET/TYPE/LRANGE/SMEMBERS/HGETALL/ZRANGE/PTTL all reflect the seeded data).
Emulator: every seeded key is absent — GET returns nil, TYPE returns 'none', collections come back empty and KEYS 'seed:*' is [].
Why: a client that bootstraps a cluster from S3 gets an empty cluster that reports healthy; the whole seeding feature is inert.
Fix: the cluster-creation path in the memorydb handler/state — read the RDB object from S3 and materialise its keys into the cluster's keyspace.
Traces: memorydb__s3.s3-rdb-seed-keys-served-and-refused-outside-acl-key-pattern.

## Evidence
create-cluster-seed-arn-in-absent-bucket-rejected: AssertionError: a seed ARN in a missing bucket gave ('ACLNotFoundFault', 'ACL <acl> not found'), expected ('InvalidParameterValueException', 'Object or bucket does not exist for S3 object: <bucket>/rdb/backup.rdb').
create-cluster-seed-arn-naming-only-a-bucket-rejected: AssertionError: CreateCluster went through with status 'creating'.
s3-rdb-seed-keys-served-and-refused-outside-acl-key-pattern: AssertionError: seeded cluster answered differently: [(['GET','seed:text'],'loaded from an rdb file',None), (['TYPE','seed:list'],{'status':'list'},{'status':'none'}), (['KEYS','seed:*'],[...],[]) ...].

## Steps to Reproduce
1. Call memorydb CreateCluster with a seed ARN whose bucket (or key) does not exist and a valid ACL; observe ACLNotFoundFault instead of InvalidParameterValueException naming the S3 object.
2. Call CreateCluster with a seed ARN naming only a bucket; observe status 'creating'.
3. Upload a valid RDB file, create a cluster seeded from it, and issue GET/TYPE/KEYS against the cluster: nothing was loaded.
