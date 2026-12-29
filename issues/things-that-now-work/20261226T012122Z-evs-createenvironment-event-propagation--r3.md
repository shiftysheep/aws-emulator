Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: 3b3f2e2269bfefe7eba769233da74e08912dbfb3

# The VCF credential secrets Amazon EVS creates in Secrets Manager during environment creation are never created, so Environment$credentials is always absent and the environment's deletion deletes no secret

_Filed: 2026-12-26T01:21:22Z_
_Operation: CreateEnvironment | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `3b3f2e2269bfefe7eba769233da74e08912dbfb3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model states twice, in its own words, that Amazon EVS CREATES managed Secrets Manager secrets while it builds an environment and DELETES them with the environment. This crate creates none at all:

* `CreateEnvironment` stores a `StoredEnvironment` with no secret field of any kind (src/ops/create_environment.rs:1020-1061 lists every stored member; there is no credential-secret member), so nothing is written to the account's Secrets Manager store the way the ten VLAN subnets are written to its EC2 store (src/ops/create_environment.rs:914-921 `provision_vlan_subnets`).
* Every `Environment` projection therefore reports `credentials` absent unconditionally — `credentials: None` is a literal, not a read of state (src/state.rs:2872) — so `CreateEnvironment`, `GetEnvironment` and `DeleteEnvironment` all answer with the member stripped, whatever the environment is.
* `DeleteEnvironment` releases the VLAN subnets and the Elastic IP associations and nothing else (src/ops/delete_environment.rs:338-342), so the "and Amazon Web Services Secrets Manager secrets that Amazon EVS created" half of the sentence it quotes is unimplemented; its own module doc says so in as many words.
* `kmsKeyId` is accepted and echoed, but it is documented as the key "used to encrypt the VCF credential pairs for SDDC Manager, NSX Manager, and vCenter appliances. These credentials are stored in Amazon Web Services Secrets Manager" — with no secret created, the stored key encrypts nothing.

This is not behaviour the crate has no reach for: `src/state/secret_resources.rs` already links the Secrets Manager service crate's own store (`use ::service_com_amazonaws_secretsmanager_secretsmanager::state as secrets;`, secret_resources.rs:60) and reads it under this service's lock for the connector credential check, exactly as `src/state/ec2_resources.rs` reads and WRITES Amazon EC2's store for the VLAN subnets. The gap is admitted in two comments, and the module doc that admits it states a premise the model contradicts: secret_resources.rs:39-40 says "the secret storing them is one the ACCOUNT holds — Amazon EVS creates none", while the `Secret` shape's own documentation says the Amazon EVS control plane creates them.

No test pins the absence: `grep -n credentials tests/all/*.rs` finds only connector `secretIdentifier` fixtures (`evs/vcf-appliance-credentials` and friends in tests/all/connectors.rs:66, tests/all/connector_credential_secret.rs:42, …) and no assertion about `Environment$credentials` or about what environment deletion does in Secrets Manager — so nothing states a reason for the divergence.

## Evidence

Smithy, `Secret` (the shape `Environment$credentials` is a list of) — `smithy_query(query="doc", shape="Secret")`:

> "A managed secret that contains the credentials for installing vCenter Server, NSX, and SDDC Manager. **During environment creation, the Amazon EVS control plane uses Amazon Web Services Secrets Manager to create, encrypt, validate, and store secrets. If you choose to delete your environment, Amazon EVS also deletes the secrets that are associated with your environment.** Amazon EVS does not provide managed rotation of secrets."

Smithy, `Environment$credentials` — `smithy_query(query="doc", shape="Environment", member="credentials")`:

> "The VCF credentials that are stored as Amazon EVS managed secrets in Amazon Web Services Secrets Manager. Amazon EVS stores credentials that are needed to install vCenter Server, NSX, and SDDC Manager."

Smithy, `DeleteEnvironment` — `smithy_query(query="doc", shape="DeleteEnvironment")`:

> "Environment deletion also deletes the associated Amazon EVS VLAN subnets **and Amazon Web Services Secrets Manager secrets that Amazon EVS created.**"

The code that does the opposite — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/state.rs:2846-2851 and :2872:

```
    /// This environment as the modelled `Environment` shape.
    ///
    /// `credentials` is left absent: the VCF credential secrets are Secrets Manager
    /// secrets Amazon EVS creates during installation, and this emulator does not
    /// create them, so there is no secret ARN to report.
    pub fn to_wire(&self) -> Environment {
...
            credentials: None,
```

The deletion half, admitted in the handler's own module doc — src/ops/delete_environment.rs:18-21:

```
//! other half of that
//! sentence, the "Amazon Web Services Secrets Manager secrets that Amazon EVS created",
//! has nothing to delete: this emulator creates no VCF credential secret, which is why
//! `Environment$credentials` is absent (see [`crate::state::StoredEnvironment`]).
```

and the handler body, which releases subnets and Elastic IPs and touches no secret — src/ops/delete_environment.rs:338-342:

```
        crate::state::ec2_resources::release_vlan_subnets(&*self.engine, &vlan_subnet_ids);
        ...
        crate::state::ec2_resources::release_elastic_ips(&*self.engine, &released_eips);
```

The premise the model contradicts — src/state/secret_resources.rs:38-41:

```
//! (`Connector` doc), and the secret storing them is one the ACCOUNT holds — Amazon EVS
//! creates none — so whether it exists is Secrets Manager's fact to state and is asked of
//! that service's OWN store accessor, exactly as [`super::ec2_resources`] asks Amazon EC2
//! about a VPC or a Dedicated Host.
```

The store it would write is already reachable from this crate — src/state/secret_resources.rs:60 and :162-166:

```
use ::service_com_amazonaws_secretsmanager_secretsmanager::state as secrets;
...
fn secrets_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<secrets::ComAmazonawsSecretsmanagerSecretsmanagerState>> {
    secrets::service_state(engine)
}
```

and the sibling cross-service write this one is missing beside — src/ops/create_environment.rs:894-921 (`provision_vlan_subnets`, "The EC2 store is written while this service's lock is held, and in the same order by `DeleteEnvironment`").

Test coverage: none. `tests/all/` mentions `credentials` only as connector `secretIdentifier` fixture names (tests/all/connectors.rs:66 `const SECRET_NAME: &str = "evs/vcf-appliance-credentials";`, tests/all/connector_credential_secret.rs:42, tests/all/refused_request_mints_no_id.rs:57). `tests/all/environment_lifecycle.rs` and `tests/all/environment_deletion_cascade.rs` assert nothing about `Environment$credentials` or about Secrets Manager state after a delete.

## Steps to Reproduce

1. Create a Secrets Manager-backed engine and call CreateEnvironment with a non-SELF_DEPLOYED vcfVersion, a valid vpcId/serviceAccessSubnetId, four hosts and a kmsKeyId.
2. Read `environment.credentials` in the CreateEnvironment response: the member is absent (src/state.rs:2872 hardcodes `credentials: None`), although the `Secret` doc says the control plane created, encrypted, validated and stored the vCenter Server / NSX / SDDC Manager secrets during environment creation.
3. List the account's Secrets Manager secrets: no Amazon EVS managed secret exists for the environment, so there is nothing for the kmsKeyId the create stored to have encrypted.
4. Wait for the environment to settle to CREATED, then call GetEnvironment: `credentials` is still absent.
5. Delete the four hosts, then call DeleteEnvironment. Observe that only the ten VLAN subnets and the Elastic IP associations are given back (src/ops/delete_environment.rs:338-342) and that no secret is deleted anywhere — the half of the DeleteEnvironment sentence reading "and Amazon Web Services Secrets Manager secrets that Amazon EVS created" has no effect, as src/ops/delete_environment.rs:18-21 states.
