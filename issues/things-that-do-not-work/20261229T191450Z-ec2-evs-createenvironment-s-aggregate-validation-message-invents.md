Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__evs.create-environment-vpc-dhcp-options-without-domain-name-rejected ec2__evs.create-environment-vpc-dhcp-options-without-ntp-servers-rejected ec2__evs.create-environment-vpc-dhcp-dns-servers-not-two-distinct-rejected ec2__evs.create-environment-vpc-dhcp-amazon-provided-dns-rejected
Issue-Key: ec2__evs.create-environment-vpc-dhcp-options-without-domain-name-rejected|_expect_refusal#14|AssertionError|assert message.startswith(_PREFIX) and message.endswith(tail), (
Issue-Key: ec2__evs.create-environment-vpc-dhcp-options-without-ntp-servers-rejected|_expect_refusal#14|AssertionError|assert message.startswith(_PREFIX) and message.endswith(tail), (
Issue-Key: ec2__evs.create-environment-vpc-dhcp-dns-servers-not-two-distinct-rejected|_expect_refusal#10|AssertionError|assert message.startswith(_PREFIX) and message.endswith(tail), (
Issue-Key: ec2__evs.create-environment-vpc-dhcp-amazon-provided-dns-rejected|_expect_refusal#17|AssertionError|assert message.startswith(_PREFIX) and message.endswith(tail), (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# ec2__evs: CreateEnvironment's aggregate validation message invents a Premium Support clause, rewords the invalid-subnet clause and omits every DHCP-option clause

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEnvironment

## Description
Two causes, both in EVS CreateEnvironment's aggregate `Request validation failure: ` message.

Cause 1 of 2: the clauses the emulator does emit are not AWS's. AWS: CreateEnvironment collects every failed precondition into one ValidationException whose message opens with the fixed prefix `Request validation failure: ` and joins the clauses with ` | `. For a subnet id that does not exist, the clause is `At least one of the provided subnet [<subnet-id>] are not valid or do not exist. Please verify the subnets exist and are valid.` — fixed text apart from the submitted subnet id(s). There is no Premium Support clause in this message. Recorded behavior only. Emulator: the message is `Request validation failure: You must be subscribed to AWS Premium Support | The service access subnet id <subnet-id> is not valid or does not exist in VPC <vpc-id>. Please verify the subnet id exists in the VPC and is valid.` — it prepends a clause AWS does not emit at all and rewrites the subnet clause (different sentence, and it interpolates the VPC id, which AWS's clause does not carry). Why: a client that parses the aggregate message to decide which precondition to fix is told it needs a support subscription it does not need, and never sees the clause AWS actually emits for the bad subnet. Fix: the CreateEnvironment validation aggregator — drop the Premium Support clause and emit AWS's subnet-clause wording.

Cause 2 of 2: the VPC's DHCP option set is never validated, so its clauses never reach the message. AWS: CreateEnvironment also checks the DHCP option set attached to the named VPC and appends a clause per failure — `The DHCP Options with id <dopt-id> (attached to VPC <vpc-id>) do not have the required 'domain-name' key`, the same sentence with `'ntp-servers'`, and `The DHCP Options with id <dopt-id> (attached to VPC <vpc-id>) has invalid configuration for domain-name-servers - please provide two distinct servers with valid IPv4 addresses or 'AmazonProvidedDNS'.` (the last also covers an `AmazonProvidedDNS` value that is not permitted here). Fixed text apart from the DHCP option set id and the VPC id. Recorded behavior only. Emulator: none of these clauses ever appears — all four checks see the same two-clause message regardless of which DHCP-option precondition they broke, so a VPC whose DHCP options lack `domain-name`, lack `ntp-servers`, name fewer than two distinct IPv4 servers, or name `AmazonProvidedDNS` is never reported as such. Why: an environment is created (or refused for the wrong reason) against a VPC whose DHCP configuration the real service rejects, and the caller gets no indication which DHCP key is at fault. Fix: CreateEnvironment's VPC/DHCP-option precondition checks and the clauses they contribute to the aggregate message. This is the behavioral evidence for the already-open static finding 20261227T051752Z-evs-createenvironment-validation--r11.md ("CreateEnvironment never checks the VPC's DHCP option set"), which is filed against service `evs` and does not carry these replay keys.

Traces: the four failing check ids below; all four exercise cause 1, and each breaks a different DHCP-option precondition for cause 2.

## Evidence
Expected (domain-name case): a message opening 'Request validation failure: ' and closing "At least one of the provided subnet [subnet-0f1e2d3c4b5a69788] are not valid or do not exist. Please verify the subnets exist and are valid. | The DHCP Options with id dopt-... (attached to VPC vpc-...) do not have the required 'domain-name' key".
Expected (ntp-servers case): the same, closing with "... do not have the required 'ntp-servers' key".
Expected (dns-servers / AmazonProvidedDNS cases): the same, closing with "... has invalid configuration for domain-name-servers - please provide two distinct servers with valid IPv4 addresses or 'AmazonProvidedDNS'."
Actual in all four: 'Request validation failure: You must be subscribed to AWS Premium Support | The service access subnet id subnet-0f1e2d3c4b5a69788 is not valid or does not exist in VPC vpc-0000002cf31206aac. Please verify the subnet id exists in the VPC and is valid.'

## Steps to Reproduce
1. Create a VPC and attach a DHCP option set that is missing 'domain-name' (then: missing 'ntp-servers'; then: 'domain-name-servers' with a single or duplicate IPv4 server; then: 'domain-name-servers' = AmazonProvidedDNS).
2. Call evs CreateEnvironment naming that VPC and a nonexistent service-access subnet id.
3. Compare the ValidationException message against the aggregate AWS emits: prefix 'Request validation failure: ', the 'At least one of the provided subnet [...]' clause, and the per-DHCP-key clause — no Premium Support clause.
