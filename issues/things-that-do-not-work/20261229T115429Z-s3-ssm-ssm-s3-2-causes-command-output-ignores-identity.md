Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__ssm.command-output-upload-uses-the-node-profile-not-the-caller s3__ssm.bucket-policy-deny-on-the-node-role-withholds-command-output-under-its-prefix s3__ssm.package-attachment-still-downloads-after-its-s3-source-object-is-deleted s3__ssm.package-without-an-s3-attachment-source-rejected
Issue-Key: s3__ssm.command-output-upload-uses-the-node-profile-not-the-caller|run#30|AssertionError|assert late == [], f"objects appeared under denied/ although the profile could not write: {late!r}"
Issue-Key: s3__ssm.bucket-policy-deny-on-the-node-role-withholds-command-output-under-its-prefix|run#27|AssertionError|assert late == [], f"objects landed under blocked/ despite the bucket policy deny: {late!r}"
Issue-Key: s3__ssm.package-attachment-still-downloads-after-its-s3-source-object-is-deleted|_attachment#19|KeyError|listed = ssm.get_document(Name=name)["AttachmentsContent"]
Issue-Key: s3__ssm.package-without-an-s3-attachment-source-rejected|run#21|KeyError|listed = ssm.get_document(Name=control)["AttachmentsContent"]
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# ssm/s3: 2 causes — command output ignores identity and bucket-policy denies on the node role, and GetDocument omits AttachmentsContent for package documents

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDocument

## Description
Two net-new causes on the SSM<->S3 boundary.

Cause 1 of 2: Run Command S3 output is written with no authorization against the node's identity or the bucket policy.
AWS: the stdout/stderr objects of a command configured with OutputS3BucketName/OutputS3KeyPrefix are uploaded by the agent using the node's instance-profile credentials, so (a) an instance profile without `s3:PutObject` for the prefix and (b) a bucket policy with an explicit `Deny` on `s3:PutObject` for the node role both leave the prefix empty — the invocation reaches a terminal status but no object is created under it. Recorded behavior only; the object layout is `<prefix>/<commandId>/<instanceId>/awsrunShellScript/0.awsrunShellScript/{stdout,stderr}`.
Emulator: in both shapes the objects land anyway — `denied/<commandId>/<instanceId>/awsrunShellScript/0.awsrunShellScript/{stdout,stderr}` and `blocked/<commandId>/<instanceId>/awsrunShellScript/0.awsrunShellScript/{stdout,stderr}` are listed while the identity policy denies the write and while the bucket policy denies the node role.
Why: the upload bypasses authorization entirely, so a client cannot verify that command output stays out of a bucket it is denied, and both the identity-policy and the resource-policy guardrails read as ineffective. Worse, data the operator deliberately fenced off is written.
Fix: the S3 output-upload path of the Run Command execution engine must evaluate the PutObject as the node's instance-profile principal against both the identity policy and the bucket policy, and withhold the objects on deny.
Traces: s3__ssm.command-output-upload-uses-the-node-profile-not-the-caller, s3__ssm.bucket-policy-deny-on-the-node-role-withholds-command-output-under-its-prefix.

Cause 2 of 2: GetDocument never returns AttachmentsContent for a document created with S3 attachments.
AWS: GetDocument on a Distributor/Package document created with `Attachments=[{'Key': 'SourceUrl'|'S3FileUrl', ...}]` returns an `AttachmentsContent` list, each entry carrying Name, Size, Hash, HashType and a presigned Url for the attachment. Smithy (com-amazonaws-ssm): GetDocumentResult member `AttachmentsContent` targets AttachmentContentList; it is the only way a client learns where the package payload lives.
Emulator: the GetDocument response has no `AttachmentsContent` key at all (botocore raises `KeyError: 'AttachmentsContent'`), for a package document whose attachment was accepted at CreateDocument time.
Why: a Distributor client cannot download the package payload, cannot verify its hash, and cannot observe that the attachment URL keeps resolving after the underlying S3 source object is deleted — the whole attachment contract is missing from the response, not merely wrong.
Fix: the GetDocument serializer/handler must project the document's stored attachments into the AttachmentsContent member (Name/Size/Hash/HashType/Url).
Traces: s3__ssm.package-attachment-still-downloads-after-its-s3-source-object-is-deleted, s3__ssm.package-without-an-s3-attachment-source-rejected.

## Evidence
Cause 1: `objects appeared under denied/ although the profile could not write: ['denied/<commandId>/<instanceId>/awsrunShellScript/0.awsrunShellScript/stderr', '.../stdout', ...]`; `objects landed under blocked/ despite the bucket policy deny: ['blocked/<commandId>/<instanceId>/awsrunShellScript/0.awsrunShellScript/stderr', '.../stdout', ...]`. Expected an empty listing under each prefix.
Cause 2: `listed = ssm.get_document(Name=name)["AttachmentsContent"]` -> `KeyError: 'AttachmentsContent'` on both checks; expected a list of attachment entries (Name, Size, Hash, HashType, Url).

## Steps to Reproduce
Cause 1a: launch a node whose instance profile has no s3:PutObject for <bucket>/denied/*; ssm:SendCommand with OutputS3BucketName=<bucket>, OutputS3KeyPrefix='denied'; after the invocation settles, ListObjectsV2 under 'denied/' — expect nothing.
Cause 1b: same with a bucket policy carrying an explicit Deny of s3:PutObject for the node role on <bucket>/blocked/*, prefix 'blocked' — expect nothing under 'blocked/'.
Cause 2: ssm:CreateDocument a Package/Distributor document with Attachments naming a zip in S3, then ssm:GetDocument(Name=<document>) and read AttachmentsContent — AWS returns the attachment entries, the emulator omits the member entirely. Repeat after deleting the S3 source object (the URL must still resolve).
