Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm-pca__s3.crl-bucket-deny-statement-overrides-service-grant-rejected acm-pca__s3.crl-bucket-explicit-deny-of-get-bucket-acl-overrides-its-grant-rejected acm-pca__s3.crl-bucket-grant-conditioned-on-another-ca-source-arn-rejected acm-pca__s3.crl-public-read-bucket-read-grants-rejected-until-object-write acm-pca__s3.owner-full-control-crl-bucket-granting-only-get-bucket-acl-rejected acm-pca__s3.public-read-crl-bucket-lacking-get-bucket-acl-grant-rejected
Issue-Key: acm-pca__s3.crl-bucket-deny-statement-overrides-service-grant-rejected|_rejection#11|AssertionError|raise AssertionError("CreateCertificateAuthority was accepted although the bucket policy "
Issue-Key: acm-pca__s3.crl-bucket-explicit-deny-of-get-bucket-acl-overrides-its-grant-rejected|run#19|AssertionError|assert denied == ("ValidationException", _NEEDS_ACL), (
Issue-Key: acm-pca__s3.crl-bucket-grant-conditioned-on-another-ca-source-arn-rejected|run#17|AssertionError|assert scoped == ("ValidationException", _NEEDS_ACL), (
Issue-Key: acm-pca__s3.crl-public-read-bucket-read-grants-rejected-until-object-write|run#7|AssertionError|assert nothing == _missing("s3:GetBucketAcl"), (
Issue-Key: acm-pca__s3.owner-full-control-crl-bucket-granting-only-get-bucket-acl-rejected|_create_refused#19|AssertionError|raise AssertionError(
Issue-Key: acm-pca__s3.public-read-crl-bucket-lacking-get-bucket-acl-grant-rejected|_create_refused#13|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA com.amazonaws.s3#AmazonS3
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# ACM Private CA ignores the CRL bucket's S3 policy: CreateCertificateAuthority accepted where AWS refuses, and the refusal names the wrong permission

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCertificateAuthority

## Description
Two net-new root causes in acm-pca's CRL-publication pre-flight against S3.

Cause 1 of 2: CreateCertificateAuthority is accepted although the CRL bucket's policy does not authorize the service principal.
AWS: when RevocationConfiguration.CrlConfiguration.Enabled is true, ACM Private CA pre-flights the named S3BucketName as the service principal acm-pca.amazonaws.com and refuses the create when any of s3:GetBucketLocation, s3:GetBucketAcl, s3:PutObject or s3:PutObjectAcl is not granted (or is explicitly denied). The modeled refusal is ValidationException (400) and AWS words it, for a missing single permission, "The ACM Private CA Service Principal 'acm-pca.amazonaws.com' requires '<action>' permissions for your S3 bucket. Check your S3 bucket permissions and try again." — fixed text with the action name as the only variable part — and, for a policy-level refusal, "Permission error with your S3 bucket. Check that your bucket policy, encryption settings, S3 Block Public Access settings, and global account permissions are configured correctly. For more information, check the service documentation." Smithy: CreateCertificateAuthority declares InvalidArgsException/InvalidPolicyException/ValidationException; the permission rule itself is recorded behavior only.
Emulator: the call returns HTTP 200 with a CertificateAuthorityArn. It is accepted when the bucket policy carries an explicit Deny of a CRL action beside the Allow, and when the bucket grants no s3:PutObject at all while S3ObjectAcl is BUCKET_OWNER_FULL_CONTROL.
Why: a client that relies on ACM-PCA refusing an unusable CRL location gets a CA that reports CREATING/ACTIVE but can never publish a CRL; the misconfiguration surfaces only later, at revocation time, and negative tests of the CRL pre-flight pass vacuously.
Fix: the CreateCertificateAuthority handler's CRL pre-flight — it must read the target bucket's policy from S3 state and evaluate it for the acm-pca.amazonaws.com principal (including explicit Deny and the aws:SourceAccount / aws:SourceArn conditions) before the CA is stored.
Traces: acm-pca__s3.crl-bucket-deny-statement-overrides-service-grant-rejected, acm-pca__s3.owner-full-control-crl-bucket-granting-only-get-bucket-acl-rejected, acm-pca__s3.public-read-crl-bucket-lacking-get-bucket-acl-grant-rejected.

Cause 2 of 2: when the pre-flight does refuse, it names the wrong permission and ignores explicit Deny and condition scoping.
AWS: the refusal names the FIRST permission the principal actually lacks, evaluated with IAM semantics — an explicit Deny of s3:GetBucketAcl beats an Allow of the same action, and an Allow conditioned on another CA's aws:SourceArn does not authorize the new CA, so both cases must be refused for s3:GetBucketAcl with the sentence above.
Emulator: the explicit-Deny case answers ValidationException with the generic "Permission error with your S3 bucket. ..." sentence instead of the GetBucketAcl sentence; the foreign-SourceArn case and the public-read/no-grant case both answer the s3:GetBucketLocation sentence although GetBucketLocation is granted and GetBucketAcl is the permission at issue.
Why: the error message is the only thing telling an operator which bucket grant to add; naming GetBucketLocation when GetBucketAcl is missing sends them to fix the wrong statement, and a client matching on the message text branches wrongly.
Fix: the same CRL pre-flight — order the permission probes as AWS does and select the message from the first action that fails evaluation, with explicit Deny and condition keys taken into account.
Traces: acm-pca__s3.crl-bucket-explicit-deny-of-get-bucket-acl-overrides-its-grant-rejected, acm-pca__s3.crl-bucket-grant-conditioned-on-another-ca-source-arn-rejected, acm-pca__s3.crl-public-read-bucket-read-grants-rejected-until-object-write.

## Evidence
crl-bucket-deny-statement-overrides-service-grant-rejected: AssertionError: CreateCertificateAuthority was accepted although the bucket policy denies the service a CRL action.
owner-full-control-crl-bucket-granting-only-get-bucket-acl-rejected: accepted with HTTPStatusCode 200 and a CertificateAuthorityArn although the bucket grants no s3:PutObject.
crl-bucket-explicit-deny-of-get-bucket-acl-overrides-its-grant-rejected: expected ('ValidationException', "The ACM Private CA Service Principal 'acm-pca.amazonaws.com' requires 's3:GetBucketAcl' permissions for your S3 bucket. Check your S3 bucket permissions and try again."), got ('ValidationException', 'Permission error with your S3 bucket. Check that your bucket policy, encryption settings, S3 Block Public Access settings, and global account permissions are configured correctly. For more information, check the service documentation.').
crl-bucket-grant-conditioned-on-another-ca-source-arn-rejected: expected the s3:GetBucketAcl sentence, got the s3:GetBucketLocation sentence.

## Steps to Reproduce
1. Create an S3 bucket and put a bucket policy that allows the acm-pca.amazonaws.com service principal s3:GetBucketLocation, s3:GetBucketAcl, s3:PutObject and s3:PutObjectAcl on the bucket and its objects, plus an explicit Deny of one of those actions for the same principal.
2. Call acm-pca CreateCertificateAuthority with RevocationConfiguration.CrlConfiguration = {Enabled: true, ExpirationInDays: 2, S3BucketName: <bucket>, S3ObjectAcl: BUCKET_OWNER_FULL_CONTROL}.
3. Observe HTTP 200 with a CertificateAuthorityArn; AWS answers ValidationException naming the denied permission.
4. Repeat with a bucket whose policy grants only s3:GetBucketAcl (no s3:PutObject) and with a grant conditioned on another CA's aws:SourceArn, and compare the message to the sentences above.
