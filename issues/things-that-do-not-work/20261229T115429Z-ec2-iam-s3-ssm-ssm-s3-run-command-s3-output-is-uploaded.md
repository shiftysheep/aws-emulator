Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__iam__s3__ssm.send-command-output-withheld-from-a-bucket-only-the-caller-can-write-until-the-node-role-is-granted
Issue-Key: ec2__iam__s3__ssm.send-command-output-withheld-from-a-bucket-only-the-caller-can-write-until-the-node-role-is-granted|run#23|AssertionError|assert leaked == [], f"output reached the bucket the node role cannot write: {leaked!r}"
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.s3#AmazonS3 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# ssm/s3: Run Command S3 output is uploaded without authorizing the node instance profile against the bucket

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Cause 1 of 1: the Run Command S3 output upload is performed with no authorization check against the managed node's instance profile.

AWS: the stdout/stderr objects for a command with OutputS3BucketName/OutputS3KeyPrefix are written BY THE SSM AGENT ON THE NODE, using the node's instance-profile credentials. When that profile has no `s3:PutObject` for the bucket/prefix (the bucket being writable only by the API caller), no object appears under the prefix at all; the invocation still reaches a terminal status but the output is withheld until the node role is granted the write, after which the objects appear. Recorded behavior only for the object layout `<prefix>/<commandId>/<instanceId>/awsrunShellScript/0.awsrunShellScript/{stdout,stderr}`.
Emulator: the objects appear under the prefix immediately even though the node role cannot write the bucket — `node-output/<commandId>/<instanceId>/awsrunShellScript/0.awsrunShellScript/stderr` and `.../stdout` are listed while the grant is still absent.
Why: the emulator uploads as the service (or as the caller) rather than as the node, so every IAM test of command-output delivery passes vacuously. A client validating that output does NOT leak into a bucket its nodes may not write gets the opposite answer, and the later "grant the node role, output now appears" transition — the whole point of the node-identity model — is unobservable.
Fix: the S3 output-upload path of the Run Command execution engine must evaluate the write as the node's instance-profile principal (identity policy and bucket policy) and withhold the objects on deny, rather than writing unconditionally.
Traces: ec2__iam__s3__ssm.send-command-output-withheld-from-a-bucket-only-the-caller-can-write-until-the-node-role-is-granted.

## Evidence
Expected: no objects under the configured prefix while the node role lacks s3:PutObject (and the objects appearing only after the grant).
Actual: `output reached the bucket the node role cannot write: ['node-output/<commandId>/<instanceId>/awsrunShellScript/0.awsrunShellScript/stderr', 'node-output/<commandId>/<instanceId>/awsrunShellScript/0.awsrunShellScript/stdout']`.

## Steps to Reproduce
1. Launch an EC2 instance with an instance profile that grants AmazonSSMManagedInstanceCore but NO s3:PutObject on the bucket below; wait for it to come Online in SSM.
2. Create an S3 bucket writable only by the API caller.
3. ssm:SendCommand AWS-RunShellScript to the node with OutputS3BucketName=<bucket> and OutputS3KeyPrefix='node-output'.
4. After the invocation reaches a terminal status, ListObjectsV2 under 'node-output/'. AWS lists nothing; the emulator lists the stdout/stderr objects.
5. Attach s3:PutObject to the node role and re-send — only now should the objects appear.
