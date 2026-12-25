Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-catalog-get-parameters-by-path-os-images
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-catalog-get-parameters-by-path-os-images
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-windows-latest/TPM-Windows_Server-2022-English-Full-Base"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-windows-latest/TPM-Windows_Server-2025-English-Full-Base"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-windows-latest/Windows_Server-2016-English-Core-Base"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-windows-latest/Windows_Server-2016-English-Full-Base"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-windows-latest/Windows_Server-2019-English-Core-Base"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-windows-latest/Windows_Server-2019-English-Full-Base"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-windows-latest/Windows_Server-2022-English-Core-Base"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-windows-latest/Windows_Server-2022-English-Full-Base"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-windows-latest/Windows_Server-2025-English-Core-Base"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/ami-windows-latest/Windows_Server-2025-English-Full-Base"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/bottlerocket/aws-k8s-1.34/x86_64/latest/image_id"].DataType
Issue-Key: ssm|GetParametersByPath|2xx->2xx|$.Parameters[Name="/aws/service/bottlerocket/aws-k8s-1.34/arm64/latest/image_id"].DataType
Issue-Related: 20261219T095403Z-ssm-aws-managed-catalogs-served-by-the-emulator.md
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: d44720c5af9d9a4ee9f206949266519725e3c676

# ssm public parameter catalog omits published AMI rows and mistypes the bottlerocket k8s image parameters

> _Note: this issue was identified against the code base at commit `d44720c5af9d9a4ee9f206949266519725e3c676`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetParametersByPath

## Description
SHARED FAULT: the seeded /aws/service public-parameter catalog does not reproduce the recorded AWS catalog - one published subtree is missing wholesale, and the rows that do exist carry the wrong data type. All three are 200 responses with diverging bodies. 3 causes.

Related open issue: 20261219T095403Z-ssm-aws-managed-catalogs-served-by-the-emulator.md records the ami-windows-latest omission (its cause 3 of 7), but its replay pointer names fixtures with no step binding, so these steps are not re-replayed by it; the DataType direction it states is also the inverse of what this corpus records. See the companion issue filed in this sweep for the DataType fault across the other ten reads.

Cause 1 of 3: the /aws/service/ami-windows-latest tree omits a large set of published parameters.
AWS: 200; GetParametersByPath over /aws/service/ami-windows-latest returns, among others, the EC2LaunchV2-, TPM- and BIOS-prefixed Windows_Server-20xx rows, the per-language Windows_Server-2016/2019/2022/2025-<language>-Full-Base rows, the SQL_20xx variants and the ECS_Optimized / EKS_Optimized-1.3x rows and their /image_id children. Each row is a full Parameter: Name, Type 'String', Value, Version, LastModifiedDate, ARN of the form arn:aws:ssm:<region>::parameter<name>, and DataType 'text'. Recorded behavior only (the model does not enumerate the public catalog); Smithy: GetParametersByPath -> Parameters -> Parameter.
Emulator: those names resolve to nothing - the keys come back as missing rows (expected a full Parameter object, got None) - and the rows it does return carry DataType 'aws:ec2:image' instead of 'text'.
Why: a client enumerating the Windows AMI catalog (to pick a base image by language, SQL edition or EKS/ECS optimisation) sees a catalog that silently lacks most of its entries, so image selection either fails or falls back to the wrong image; a subsequent GetParameter on one of those names is refused ParameterNotFound where AWS answers 200.
Fix: the seeded public-parameter state for the /aws/service/ami-windows-latest subtree (the catalog rows must be the recorded published set, not a generated subset), and the DataType carried on each seeded row.
Traces: ssm-catalog-get-parameters-by-path-os-images#task#4.

Cause 2 of 3: /aws/service/bottlerocket/aws-k8s-1.34/x86_64/latest/image_id reports the wrong DataType.
AWS: 200 with that row's DataType 'text'.
Emulator: DataType 'aws:ec2:image'.
Why: as in the companion DataType issue - a client branching on the data type, or round-tripping it into PutParameter, takes a branch AWS never puts it on.
Fix: the GetParametersByPath handler / the seeded parameter row's data type.
Traces: ssm-catalog-get-parameters-by-path-os-images#task#10.

Cause 3 of 3: /aws/service/bottlerocket/aws-k8s-1.34/arm64/latest/image_id reports the wrong DataType.
AWS: 200 with that row's DataType 'text'.
Emulator: DataType 'aws:ec2:image'.
Why / Fix: as cause 2.
Traces: ssm-catalog-get-parameters-by-path-os-images#task#11.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator.

Cause 1 - ssm-catalog-get-parameters-by-path-os-images#task#4, GetParametersByPath, expected status 200 / actual 200:
  $.Parameters[Name="/aws/service/ami-windows-latest/EC2LaunchV2-Windows_Server-2016-English-Full-Base"]: missing (expected {'ARN': 'arn:aws:ssm:us-west-2::parameter/aws/service/ami-windows-latest/EC2LaunchV2-Windows_Server-2016-English-Full-Base', 'DataType': 'text', 'LastModifiedDate': <shaped>, 'Name': ..., 'Type': 'String', 'Value': <shaped>, 'Version': <shaped>}, got None)
  $.Parameters[Name="/aws/service/ami-windows-latest/Windows_Server-2016-German-Full-Base"]: missing (... got None)
  $.Parameters[Name="/aws/service/ami-windows-latest/Windows_Server-2016-Japanese-Full-SQL_2017_Web"]: missing (... got None)
  $.Parameters[Name="/aws/service/ami-windows-latest/Windows_Server-2019-English-Full-EKS_Optimized-1.31"]: missing (... got None)
  ... the divergence key list names several hundred further missing rows across the TPM-, BIOS-, EC2LaunchV2-, per-language, SQL_20xx and ECS/EKS_Optimized families, plus .DataType mismatches on the rows that are present.

Cause 2 - ssm-catalog-get-parameters-by-path-os-images#task#10, GetParametersByPath, 200/200:
  $.Parameters[Name="/aws/service/bottlerocket/aws-k8s-1.34/x86_64/latest/image_id"].DataType: value_mismatch (expected 'text', got 'aws:ec2:image')

Cause 3 - ssm-catalog-get-parameters-by-path-os-images#task#11, GetParametersByPath, 200/200:
  $.Parameters[Name="/aws/service/bottlerocket/aws-k8s-1.34/arm64/latest/image_id"].DataType: value_mismatch (expected 'text', got 'aws:ec2:image')

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Replay fixture ssm-catalog-get-parameters-by-path-os-images, step task#4: GetParametersByPath with Path=/aws/service/ami-windows-latest (recursive). Diff the returned Parameters[].Name set against the recorded one - the EC2LaunchV2-, TPM-, BIOS-, per-language, SQL_20xx and ECS/EKS_Optimized rows are absent.
3. Replay the same fixture's steps task#10 and task#11 (GetParametersByPath over /aws/service/bottlerocket/aws-k8s-1.34/{x86_64,arm64}/latest) and compare image_id's DataType against the recorded 'text'.
