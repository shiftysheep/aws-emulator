Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__cloudtrail__kms.aws-acm-key-encrypting-every-imported-private-key-refuses-direct-use-rejected
Issue-Key: acm__cloudtrail__kms.aws-acm-key-encrypting-every-imported-private-key-refuses-direct-use-rejected|run#20|Timeout|time.sleep(min(2 * 1.5 ** reads, 15))
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.kms#TrentService
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# The aws/acm managed-key direct-use check never reaches a verdict (times out at 60s)

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Encrypt

## Description
Cause 1 of 1: the cross-service path that imports a certificate, finds the AWS-managed aws/acm key behind it and proves a direct kms:Encrypt under that key is refused does not complete inside the check budget — the emulator never produces the terminal answer the check waits for.

AWS: a direct Encrypt under the AWS-managed alias aws/acm is refused, because the key's resource policy grants only ACM. The refusal names the caller and the key: "User: <caller ARN> is not authorized to perform: kms:Encrypt on resource: <key ARN> because no resource-based policy allows the kms:Encrypt action" — fixed text with <caller ARN> taken from the request's principal and <key ARN> from the alias's target key. Smithy (kms): Encrypt is modelled with KeyId and the AccessDenied class of refusal is service-common; the per-call ordering here is recorded behavior only.

Emulator: the check is killed at 60s with no response recorded ("Check timed out after 60.0s"), so neither the alias resolution nor the refusal is observable.

Hypothesis: the stall is the same missing audit path reported for acm__cloudtrail — the check waits on CloudTrail records for the ACM/KMS calls that never arrive. The timeout itself, not the hypothesis, is the finding.

Why: a client proving that AWS-managed keys cannot be used directly gets no answer at all; a test harness hangs rather than failing fast.

Fix: whichever component leaves the call pending — the aws/acm alias/managed-key state in KMS and its Encrypt authorization, plus the CloudTrail recorder the check polls — must answer within the normal request budget.

Traces: acm__cloudtrail__kms.aws-acm-key-encrypting-every-imported-private-key-refuses-direct-use-rejected.

## Evidence
Expected: a direct Encrypt under alias aws/acm refused with the kms:Encrypt resource-policy message above, inside the check's time budget.
Actual: "Check timed out after 60.0s" — no verdict.

## Steps to Reproduce
1. Import a certificate into ACM, resolve the aws/acm alias to its key ARN.
2. Call kms Encrypt directly against that key/alias.
3. Observe the check never terminates within 60s.
