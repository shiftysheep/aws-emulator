Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.dwin-windows-password-data-decrypts-with-its-key-pair
Issue-Key: ec2__ssm.dwin-windows-password-data-decrypts-with-its-key-pair|run#37|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 8818c36c7c7ca3c25bd0ffe728772382d4e2ac29

# GetPasswordData on a Windows instance never publishes encrypted password data, so the flow outlives the check budget

> _Note: this issue was identified against the code base at commit `8818c36c7c7ca3c25bd0ffe728772382d4e2ac29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPasswordData

## Description
Cause 1 of 1: a Windows instance launched with a key pair never produces password data, so the check's bounded poll of GetPasswordData never succeeds and the process is killed at its 60 s budget.
AWS: recorded behavior only for the timing; the shape is modelled. Against AWS, an instance launched from a Windows AMI with KeyName set eventually answers GetPasswordData with a non-empty PasswordData member keyed to the requested InstanceId; the blob is base64 of exactly one RSA block under the launch key pair's modulus (modulus_bits/8 bytes), decrypts with that key pair's private key to a printable, whitespace-free Administrator password of at least 12 characters, does NOT decrypt under a different key pair, and a Linux instance launched from the same key pair in the same subnet never produces any password data at all.
Emulator: "Check timed out after 60.0s" — GetPasswordData keeps answering with empty PasswordData (the poll's predicate is bool(PasswordData)) and the flow never reaches a terminal answer, so no status, code or message is produced to compare.
Why: every client that recovers a Windows Administrator password (the console's 'Get password', `aws ec2 get-password-data`, and the `password_data_available` waiter) blocks forever instead of being served or told the data is not ready; an automation that gates on the waiter never proceeds.
Fix: the EC2 get_password_data handler and the instance state that backs it — a Windows-platform instance launched with a KeyName must, once running, hold password data encrypted to that key pair's public key and serve it (base64, one RSA block) from GetPasswordData, while a non-Windows instance keeps it empty. Related but NOT covering this check: open issue 20261206T075757Z-ec2-ssm-2-causes-aws-runpowershellscript-on-a.md owns the sibling Windows-guest checks; the replay report does not list this check's key under it.
Traces: ec2__ssm.dwin-windows-password-data-decrypts-with-its-key-pair.

## Evidence
check ec2__ssm.dwin-windows-password-data-decrypts-with-its-key-pair [mismatch]:
  expected: GetPasswordData(InstanceId=<windows instance>) eventually returns a non-empty PasswordData keyed to that InstanceId, decoding to exactly modulus_bits/8 bytes and decrypting under the launch key pair to a printable, whitespace-free password of >= 12 characters; the other key pair must not decrypt it; the Linux instance from the same key pair never produces password data.
  actual:   "Error: Check timed out after 60.0s" — PasswordData stayed empty for the whole poll.

## Steps to Reproduce
1. GetParameter /aws/service/ami-windows-latest/Windows_Server-2022-English-Full-Base and /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64; DescribeImages must report Platform='windows' for the first and no Platform for the second.
2. CreateKeyPair twice (KeyType=rsa, KeyFormat=pem) and keep both private keys; confirm the moduli differ.
3. Create a private VPC/subnet/security group with no internet gateway in an AZ offering both t3.large and t3.micro.
4. RunInstances the Windows AMI as t3.large with KeyName=<first key pair> in that subnet.
5. Poll GetPasswordData(InstanceId=<that instance>) until PasswordData is non-empty.
6. Observe PasswordData stays empty and the check is killed at 60 s.
