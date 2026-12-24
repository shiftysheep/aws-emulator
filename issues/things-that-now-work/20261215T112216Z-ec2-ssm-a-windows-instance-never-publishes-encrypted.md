Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.dwin-windows-password-data-decrypts-with-its-key-pair
Issue-Key: ec2__ssm.dwin-windows-password-data-decrypts-with-its-key-pair|run#37|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 4347dcc033acb55d68c7ffcdd3b2b45fd62d40eb

# ec2__ssm: a Windows instance never publishes encrypted password data, so the GetPasswordData flow never settles

> _Note: this issue was identified against the code base at commit `4347dcc033acb55d68c7ffcdd3b2b45fd62d40eb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPasswordData

## Description
The Windows-guest password-data scenario never reaches its effect: the check is killed by the suite's 60 s budget while still waiting on the emulator, having asserted nothing. 1 cause.

Cause 1 of 1 — GetPasswordData never yields password data for a Windows instance.
AWS: Smithy (com.amazonaws.ec2#AmazonEC2) models GetPasswordData with input {InstanceId (required), DryRun} and output GetPasswordDataResult {instanceId: String, timestamp: DateTime, passwordData: PasswordData (sensitive)}, and declares no errors — the call always answers 200. For an instance launched from a Windows-platform AMI (DescribeImages reports Platform="windows" only for Windows images) EC2 returns, once the guest has generated it, a non-empty base64 passwordData blob that is the Administrator password RSA-encrypted to the public half of the key pair named in the launch request: it decrypts with that key pair's private key and with no other. For an instance launched from a non-Windows AMI passwordData stays the empty string for the life of the instance. The check polls GetPasswordData for up to 1200 s for the non-empty Windows blob, and separately holds a 120 s window over a Linux instance from the same key pair and subnet asserting its passwordData stays "".
Emulator: the scenario produces no such effect within the suite's 60 s per-check budget — verdict mismatch, 'Error: Check timed out after 60.0s', with no assertion reached, so nothing about status, error code or message diverged; what diverges is that the awaited Windows password blob never materializes. Hypothesis: a launch from a Windows AMI never populates an encrypted Administrator password in instance state, so GetPasswordData keeps answering 200 with an empty passwordData and the poll can never be satisfied.
Why: every client that bootstraps a Windows host — aws ec2 get-password-data, the console's 'Get Windows password', Terraform's windows_password_data, and any RDP/WinRM automation that waits for the Administrator password — blocks until its own timeout instead of obtaining a credential, and the negative half (a Linux instance must never publish password data) can no longer be distinguished from the positive one.
Fix: the EC2 GetPasswordData handler and the RunInstances/instance-state code that should generate and store the key-pair-encrypted Administrator password when the launch AMI's platform is Windows (services/service-com-amazonaws-ec2-amazonec2/src/ops/get_password_data.rs and the instance-launch state it reads). Open issue 20261209T142827Z-ec2-volume-and-snapshot-timestamps-mis-serialized-and.md touches the same response builder but only for the omitted timestamp member on an already-populated response; it does not cover the blob never being produced.
Traces: ec2__ssm.dwin-windows-password-data-decrypts-with-its-key-pair.

## Evidence
Failing check ec2__ssm.dwin-windows-password-data-decrypts-with-its-key-pair, verdict [mismatch], detail 'Error: Check timed out after 60.0s'.

Expected (AWS): after launching a t3.large from the AMI resolved by SSM parameter /aws/service/ami-windows-latest/Windows_Server-2022-English-Full-Base with KeyName set to a freshly created RSA key pair, GetPasswordData(InstanceId=<windows instance>) eventually answers 200 with a non-empty passwordData whose base64 blob decrypts under that key pair's private key (and fails to decrypt under a second, different key pair); GetPasswordData(InstanceId=<linux instance launched from the same key pair in the same subnet>) answers 200 with passwordData == "" throughout.

Actual (emulator): the check never reaches any of those assertions — it is still waiting when the harness kills it at 60 s, i.e. no non-empty passwordData is ever observed for the Windows instance. Values such as the instance ids, key-pair names, AMI ids and the password itself are per-run; the requirement is that a Windows launch produces a non-empty, key-pair-decryptable blob and a non-Windows launch produces an empty one.

## Steps to Reproduce
1. Resolve /aws/service/ami-windows-latest/Windows_Server-2022-English-Full-Base via ssm:GetParameter and confirm ec2:DescribeImages reports Platform="windows" for it.
2. ec2:CreateKeyPair (KeyType=rsa, KeyFormat=pem) and keep the returned KeyMaterial; create a second key pair for the wrong-key leg.
3. Launch a t3.large from that Windows AMI into a private subnet with the first key pair, and a t3.micro from the Amazon Linux AMI into the same subnet with the same key pair.
4. Poll ec2:GetPasswordData on the Windows instance: it must return a non-empty passwordData that decrypts with the first key pair's private key and not with the second's.
5. Poll ec2:GetPasswordData on the Linux instance: passwordData must remain "" while the Windows blob is still present.
6. Re-replay check ec2__ssm.dwin-windows-password-data-decrypts-with-its-key-pair.
