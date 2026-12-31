// SPDX-License-Identifier: CC0-1.0

//! What a function placed on a capacity provider's MANAGED INSTANCES reports about that
//! placement.
//!
//! `CapacityProviderConfig` is "configuration for the capacity provider that manages compute
//! resources for Lambda functions", whose one required
//! `LambdaManagedInstancesCapacityProviderConfig` names the provider the function's execution
//! environments run on — so a configuration carrying one is a function running on Lambda
//! Managed Instances ([`runs_on_managed_instances`], the one reading of that question, which
//! [`super::max_timeout_seconds`] asks of the same member for the `Timeout` ceiling).
//!
//! Three things about such a function differ from one Lambda places on its own fleet, and all
//! three are read through this module so the create's answer, `PublishVersion`,
//! `UpdateFunctionCode`, `UpdateFunctionConfiguration`, `GetFunction`,
//! `GetFunctionConfiguration` and a listing entry cannot disagree
//! ([`super::FunctionRecord::configuration`] is the single projection they all go through):
//!
//! * the placement is always in force, so every optional member of it is reported — at the
//!   value the request stated, and at the placement's own default where it stated none
//!   ([`reported_capacity_provider_config`]), exactly as a read of the capacity provider
//!   itself reports the configuration it runs under ([`super::capacity_provider_configuration`]);
//! * the function carries a `ConfigSha256`, the hash of the configuration the provider is
//!   running ([`config_sha256`]);
//! * the function carries NO `SnapStart` setting ([`reports_snap_start`]).
//!
//! And a version PUBLISHED from such a configuration is a resource the provider has to take
//! on, so it reports its own creation until the clock makes that due
//! ([`super::FunctionVersionRecord::creating_due`]).
//!
//! # What a managed-instances function may be configured with
//!
//! The placement also narrows two members of the configuration that names it, and both are
//! judged on the REQUEST — before the provider the placement references is resolved, because
//! they are properties of the configuration asked for rather than of the resource it points at:
//!
//! * `MemorySize` reaches a FLOOR no other function is held to
//!   ([`managed_instances_memory_floor_refusal`]);
//! * `Runtime` has to be one whose execution environments the provider's compute runs
//!   ([`managed_instances_runtime_refusal`]).

use super::{CapacityProviderConfig, FunctionConfig};
use crate::ops::types::LambdaManagedInstancesCapacityProviderConfig;

/// Whether the configuration `capacity_provider_config` describes runs on Lambda Managed
/// Instances: a function that names a capacity provider does, and one Lambda places on its own
/// fleet does not.
#[must_use]
pub fn runs_on_managed_instances(
    capacity_provider_config: Option<&CapacityProviderConfig>,
) -> bool {
    capacity_provider_config.is_some()
}

/// The memory in GiB allocated per vCPU to the execution environments of a managed-instances
/// function whose placement names none — "the amount of memory in GiB allocated per vCPU for
/// execution environments", modelled `@range(min: 2, max: 8)`, so this default is the floor of
/// what the member admits.
///
/// RECORDED behaviour for the default itself: the model states none, and AWS is recorded
/// reporting it for a function created with a placement that named only its provider (corpus
/// `simparity-wire-aws-v1`, fixtures
/// `create-function-timeout-ceiling-standard-and-managed-instances` and
/// `lambda-function-scaling-config-published-version`).
pub const DEFAULT_EXECUTION_ENVIRONMENT_MEMORY_GIB_PER_VCPU: f64 = 2.0;

/// The number of concurrent execution environments each compute instance of a managed-instances
/// function may run when its placement names none — "the maximum number of concurrent execution
/// environments that can run on each compute instance", modelled `@range(min: 1, max: 1600)`.
///
/// RECORDED from the same answers as
/// [`DEFAULT_EXECUTION_ENVIRONMENT_MEMORY_GIB_PER_VCPU`].
pub const DEFAULT_PER_EXECUTION_ENVIRONMENT_MAX_CONCURRENCY: i32 = 16;

/// The smallest `MemorySize` a function running on Lambda Managed Instances may be configured
/// with, in MB.
///
/// `MemorySize` is "the amount of memory available to your function at runtime", modelled
/// `@range(min: 128, max: 32768)` (`smithy_query(query="shape", shape="MemorySize")`) and
/// narrowed further by the account quota a function is held to
/// ([`super::MAX_MEMORY_SIZE_MB`]) — both of which are ceilings. The execution environments of a
/// managed-instances function run on the capacity provider's own compute, which is sized per
/// vCPU rather than per environment, so such a function is held to a FLOOR as well: a value
/// every other bound admits is still refused for one.
///
/// RECORDED behaviour: corpus `simparity-wire-aws-v1`, fixtures
/// `lambda-create-function-absent-capacity-provider`,
/// `lambda-create-function-absent-capacity-provider-memory-and-runtimes` and
/// `lambda-create-function-absent-capacity-provider-memory-sizes-and-runtimes`, where a
/// `CreateFunction` naming a placement and a smaller `MemorySize` is answered `400` with
/// [`managed_instances_memory_floor_message`] — and answered it even though the placement names
/// a provider the account does not hold, which is why the member is judged before the reference
/// is resolved.
pub const MIN_MANAGED_INSTANCES_MEMORY_SIZE_MB: i32 = 2048;

/// The sentence a `MemorySize` below that floor is refused with: the member, and the floor a
/// managed-instances function's memory has to reach.
///
/// Worded as this service words every other bound on the VALUE of a member
/// (`super::configuration_quota_refusal`, whose `MemorySize` ceiling clause this stands beside),
/// with the floor itself the one figure in it; nothing of the request is echoed, because what
/// the caller has to change is the value it already sent.
#[must_use]
pub fn managed_instances_memory_floor_message() -> String {
    format!(
        "'MemorySize' value failed to satisfy constraint: Lambda Managed Instance functions \
         must have memory size greater than or equal to {MIN_MANAGED_INSTANCES_MEMORY_SIZE_MB}"
    )
}

/// The refusal a request that configures `capacity_provider_config` with `memory_size` owes
/// when that memory is below the floor such a function is held to, and `None` otherwise.
///
/// `memory_size` is the value the REQUEST states for the member; a request that states none
/// states no value for the constraint to be about, and leaves the function at the memory the
/// member's own default gives it.
#[must_use]
pub fn managed_instances_memory_floor_refusal(
    capacity_provider_config: Option<&CapacityProviderConfig>,
    memory_size: Option<i32>,
) -> Option<String> {
    let under_the_floor = runs_on_managed_instances(capacity_provider_config)
        && memory_size.is_some_and(|megabytes| megabytes < MIN_MANAGED_INSTANCES_MEMORY_SIZE_MB);
    under_the_floor.then(managed_instances_memory_floor_message)
}

/// Lambda Managed Instances, as the refusal below names the feature a runtime either supports
/// or does not: the compute `CapacityProviderConfig` places a function's execution environments
/// on ("configuration for the capacity provider that manages compute resources for Lambda
/// functions").
pub const MANAGED_INSTANCES_FEATURE: &str = "Lambda Managed Instances";

/// The VERSION each runtime family gains the managed-instances feature at: the identifier of the
/// earliest release of that family whose execution environments Lambda Managed Instances runs.
///
/// The model declares no such list — `Runtime` is one flat enum
/// (`smithy_query(query="shape", shape="Runtime")`) and nothing on `CapacityProviderConfig`
/// narrows it — so where each family's support starts is RECORDED rather than derived, and the
/// rule it is read by is the one AWS states per family: a family gains the feature at a release
/// and keeps it from there on, so every LATER release of that family carries it too
/// ([`runtime_supports_managed_instances`]) and a family no recording shows served carries it at
/// no release at all.
///
/// RECORDED (corpus `simparity-wire-aws-v1`): `python3.13` from
/// `create-function-timeout-ceiling-standard-and-managed-instances`, whose managed-instances
/// function is created on it; `nodejs22.x` and `python3.14` from
/// `lambda-create-function-absent-capacity-provider` and
/// `lambda-create-function-absent-capacity-provider-memory-and-runtimes`, where a create on each
/// is answered the provider's own not-found refusal — the answer a request that cleared every
/// member constraint gets. The same fixtures record `python3.12` and `nodejs20.x` refused for the
/// feature, which is what fixes each floor between the release below it and the release at it.
const MANAGED_INSTANCES_RUNTIME_FLOORS: &[&str] = &["nodejs22.x", "python3.13"];

/// The runtime family an identifier names and the version it carries inside it, or `None` when
/// the identifier is not `<family><version>` at all.
///
/// A runtime identifier is a family name followed by its release, spelled as that family spells
/// one (`python3.13`, `nodejs22.x`, `java21`), so the family is the leading run of letters and
/// everything after it is the version. `None` for an identifier with no version run (`provided`,
/// `custom`) and for one whose version carries anything but digits, `.` and the `x` a family
/// writes for a minor it does not pin (`nodejs4.3-edge`, `provided.al2023`) — a value this rule
/// cannot order against a floor, and so one no floor covers.
fn runtime_family_and_version(runtime: &str) -> Option<(&str, Vec<u32>)> {
    let boundary = runtime.find(|character: char| !character.is_ascii_alphabetic())?;
    let (family, version) = runtime.split_at(boundary);
    let mut components: Vec<u32> = Vec::new();
    for component in version.split('.') {
        // The `x` a family writes for a minor it does not pin orders below every pinned one.
        match component {
            "x" => components.push(0),
            digits => components.push(digits.parse::<u32>().ok()?),
        }
    }
    Some((family, components))
}

/// Whether `runtime` carries the managed-instances feature: its family has a floor
/// ([`MANAGED_INSTANCES_RUNTIME_FLOORS`]) and its own version is at or above that floor.
///
/// A request that states NO runtime states none to judge — a container-image function brings its
/// own, and "you do not need to specify the handler and runtime properties" for one — so it is
/// not held to the rule.
#[must_use]
pub fn runtime_supports_managed_instances(runtime: Option<&str>) -> bool {
    let Some(named) = runtime else {
        return true;
    };
    let Some((family, version)) = runtime_family_and_version(named) else {
        return false;
    };
    MANAGED_INSTANCES_RUNTIME_FLOORS
        .iter()
        .filter_map(|floor| runtime_family_and_version(floor))
        .any(|(floor_family, floor_version)| floor_family == family && version >= floor_version)
}

/// The sentence a runtime that does not carry `feature` is refused with: the runtime the request
/// named, and the feature it asked for on it.
///
/// Fixed text around those two, both of which the request carried; nothing is read out of any
/// store, so it is stated before anything the request references is resolved.
#[must_use]
pub fn unsupported_feature_runtime_message(runtime: &str, feature: &str) -> String {
    format!("Runtime Enum {runtime} does not support specified feature: {feature}")
}

/// The refusal a request that places `runtime` on `capacity_provider_config` owes when that
/// runtime does not carry the managed-instances feature, and `None` when it does — and for every
/// request that configures no placement at all.
#[must_use]
pub fn managed_instances_runtime_refusal(
    capacity_provider_config: Option<&CapacityProviderConfig>,
    runtime: Option<&str>,
) -> Option<String> {
    if !runs_on_managed_instances(capacity_provider_config)
        || runtime_supports_managed_instances(runtime)
    {
        return None;
    }
    runtime.map(|named| unsupported_feature_runtime_message(named, MANAGED_INSTANCES_FEATURE))
}

/// The `CapacityProviderConfig` a function is PLACED under: the provider it names, with each
/// optional member of the placement at the value it was configured with and at the
/// placement's own default where it was configured with none.
///
/// Both optional members are settings of compute that is always running the function — the
/// memory each vCPU is given and how many environments share an instance — so a caller reading
/// the function back is told the values in effect rather than only the ones it happened to
/// state. `None` for a function that names no capacity provider: there is no placement to
/// report defaults for.
#[must_use]
pub fn reported_capacity_provider_config(
    stored: Option<&CapacityProviderConfig>,
) -> Option<CapacityProviderConfig> {
    stored.map(|stored| {
        let placement = &stored.lambda_managed_instances_capacity_provider_config;
        CapacityProviderConfig {
            lambda_managed_instances_capacity_provider_config:
                LambdaManagedInstancesCapacityProviderConfig {
                    capacity_provider_arn: placement.capacity_provider_arn.clone(),
                    per_execution_environment_max_concurrency: Some(
                        placement
                            .per_execution_environment_max_concurrency
                            .unwrap_or(DEFAULT_PER_EXECUTION_ENVIRONMENT_MAX_CONCURRENCY),
                    ),
                    execution_environment_memory_gi_b_per_v_cpu: Some(
                        placement
                            .execution_environment_memory_gi_b_per_v_cpu
                            .unwrap_or(DEFAULT_EXECUTION_ENVIRONMENT_MEMORY_GIB_PER_VCPU),
                    ),
                },
        }
    })
}

/// Whether a function holding `capacity_provider_config` reports a `SnapStart` setting at all.
///
/// `SnapStart` "create[s] a snapshot of the initialized execution environment when you publish
/// a function version", which is a feature of the execution environments LAMBDA manages: the
/// environments of a managed-instances function run on the capacity provider's own compute, so
/// there is no such setting to report for one and AWS reports no member — while every function
/// Lambda places itself reports one, defaulted where the caller set no `ApplyOn`.
///
/// RECORDED behaviour: AWS answers a managed-instances function's create and read with no
/// `SnapStart` member at all (corpus `simparity-wire-aws-v1`, the two fixtures
/// [`DEFAULT_EXECUTION_ENVIRONMENT_MEMORY_GIB_PER_VCPU`] names).
#[must_use]
pub fn reports_snap_start(capacity_provider_config: Option<&CapacityProviderConfig>) -> bool {
    !runs_on_managed_instances(capacity_provider_config)
}

/// The `ConfigSha256` a function reports — "the SHA256 hash of the function configuration" —
/// or `None` for a function that reports none.
///
/// It is the value a client compares across reads to detect that the configuration the compute
/// is running has DRIFTED from the one it deployed, so it is a digest of the configuration's
/// own content: the same configuration always hashes to the same value, and a change to any
/// member of it changes the hash. The two stamps that are not configuration — when it was last
/// written and which revision it is at, both minted per write — are left out, so the digest
/// answers "is this the same configuration?" rather than "was it written again?".
///
/// Only a function running on Lambda Managed Instances reports it: the hash is what the
/// capacity provider's compute is matched against, and AWS is recorded answering a function it
/// places on its own fleet with no `ConfigSha256` member at all (corpus
/// `simparity-wire-aws-v1`, the standard function of
/// `create-function-timeout-ceiling-standard-and-managed-instances`).
#[must_use]
pub fn config_sha256(config: &FunctionConfig) -> Option<String> {
    if !runs_on_managed_instances(config.capacity_provider_config.as_ref()) {
        return None;
    }
    // The digest is taken over the configuration record itself rather than over a hand-written
    // list of its members, so a member added to the configuration later is hashed with it
    // instead of silently leaving the digest unchanged. Every field of it orders
    // deterministically (its maps are ordered maps), so one configuration renders to one text.
    let hashed = FunctionConfig {
        last_modified: String::new(),
        revision_id: String::new(),
        ..config.clone()
    };
    Some(super::code_sha256(format!("{hashed:?}").as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One placement naming `provider` and carrying the two optional members as given.
    fn placement(
        concurrency: Option<i32>,
        memory: Option<f64>,
    ) -> CapacityProviderConfig {
        CapacityProviderConfig {
            lambda_managed_instances_capacity_provider_config:
                LambdaManagedInstancesCapacityProviderConfig {
                    capacity_provider_arn:
                        "arn:aws:lambda:us-east-1:000000000000:capacity-provider:fleet".to_string(),
                    per_execution_environment_max_concurrency: concurrency,
                    execution_environment_memory_gi_b_per_v_cpu: memory,
                },
        }
    }

    /// RULE: a function placed on a capacity provider's managed instances is refused a
    /// `MemorySize` below the floor such a function is held to, and a function Lambda places
    /// itself is held to no floor beyond the member's own.
    ///
    /// The rows span what the rule generalises over: the PLACEMENT (one stated, none stated),
    /// and the VALUE against the floor (the member's own modelled minimum, one below the floor,
    /// the floor itself, one above it, the account quota's own ceiling, and no value at all).
    #[test]
    fn a_managed_instances_function_is_held_to_its_own_memory_floor() {
        let on_provider = placement(None, None);
        let floor = MIN_MANAGED_INSTANCES_MEMORY_SIZE_MB;
        // (the case, the placement stated, the MemorySize stated, whether it is refused)
        let rows: Vec<(&str, Option<&CapacityProviderConfig>, Option<i32>, bool)> = vec![
            (
                "a managed-instances function at the member's modelled minimum",
                Some(&on_provider),
                Some(128),
                true,
            ),
            (
                "a managed-instances function one MB below the floor",
                Some(&on_provider),
                Some(floor - 1),
                true,
            ),
            (
                "a managed-instances function at the floor",
                Some(&on_provider),
                Some(floor),
                false,
            ),
            (
                "a managed-instances function one MB above the floor",
                Some(&on_provider),
                Some(floor + 1),
                false,
            ),
            (
                "a managed-instances function at the account quota's ceiling",
                Some(&on_provider),
                Some(super::super::MAX_MEMORY_SIZE_MB),
                false,
            ),
            (
                "a managed-instances function stating no MemorySize at all",
                Some(&on_provider),
                None,
                false,
            ),
            (
                "a function Lambda places itself, at the member's modelled minimum",
                None,
                Some(128),
                false,
            ),
            (
                "a function Lambda places itself, one MB below the floor",
                None,
                Some(floor - 1),
                false,
            ),
        ];
        for (case, stated, memory_size, refused) in rows {
            let answered = managed_instances_memory_floor_refusal(stated, memory_size);
            assert_eq!(
                answered.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {answered:?}"
            );
            if let Some(message) = answered {
                assert_eq!(
                    message,
                    format!(
                        "'MemorySize' value failed to satisfy constraint: Lambda Managed \
                         Instance functions must have memory size greater than or equal to \
                         {floor}"
                    ),
                    "case {case:?}: expected the floor sentence, got {message:?}"
                );
            }
        }
    }

    /// RULE: a placement may only be configured with a runtime that carries the
    /// managed-instances feature, and the refusal names that runtime and that feature.
    ///
    /// The rows span what the rule generalises over: the PLACEMENT (one stated, none stated) and
    /// the RUNTIME (one the feature covers, ones it does not from three language families, and
    /// no runtime at all — the container-image function, which states none).
    #[test]
    fn a_placement_is_refused_a_runtime_that_does_not_carry_the_feature() {
        let on_provider = placement(None, None);
        // (the case, the placement stated, the runtime stated, whether it is refused)
        let rows: Vec<(&str, Option<&CapacityProviderConfig>, Option<&str>, bool)> = vec![
            (
                "a placement on a runtime the feature covers",
                Some(&on_provider),
                Some("python3.13"),
                false,
            ),
            (
                "a placement on a runtime of another family the feature covers",
                Some(&on_provider),
                Some("nodejs22.x"),
                false,
            ),
            (
                "a placement on a later release of a covered family",
                Some(&on_provider),
                Some("python3.14"),
                false,
            ),
            (
                "a placement on a release later than any this model declares, of a covered family",
                Some(&on_provider),
                Some("nodejs30.x"),
                false,
            ),
            (
                "a placement on an earlier python runtime",
                Some(&on_provider),
                Some("python3.12"),
                true,
            ),
            (
                "a placement on an earlier node runtime",
                Some(&on_provider),
                Some("nodejs20.x"),
                true,
            ),
            (
                "a placement on a family no recording shows served",
                Some(&on_provider),
                Some("java21"),
                true,
            ),
            (
                "a placement on a runtime that carries no version at all",
                Some(&on_provider),
                Some("provided"),
                true,
            ),
            (
                "a placement on an OS-only runtime",
                Some(&on_provider),
                Some("provided.al2023"),
                true,
            ),
            (
                "a placement on a container image, which states no runtime",
                Some(&on_provider),
                None,
                false,
            ),
            (
                "no placement, on a runtime the feature does not cover",
                None,
                Some("python3.12"),
                false,
            ),
        ];
        for (case, stated, runtime, refused) in rows {
            let answered = managed_instances_runtime_refusal(stated, runtime);
            assert_eq!(
                answered.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {answered:?}"
            );
            if let Some(message) = answered {
                assert_eq!(
                    message,
                    format!(
                        "Runtime Enum {} does not support specified feature: \
                         {MANAGED_INSTANCES_FEATURE}",
                        runtime.unwrap_or_default()
                    ),
                    "case {case:?}: expected the unsupported-feature sentence, got {message:?}"
                );
            }
        }
    }

    /// RULE: every optional member of a placement is reported — at the configured value, and at
    /// the placement's default where none was configured.
    ///
    /// The rows span what the rule generalises over: which of the two members is configured,
    /// each bound of each member's range, and a placement that configures neither.
    #[test]
    fn a_placement_reports_the_values_in_effect_for_both_of_its_optional_members() {
        // (the case, the stored placement, the concurrency in effect, the memory in effect)
        let rows: Vec<(&str, CapacityProviderConfig, i32, f64)> = vec![
            (
                "a placement naming only its provider",
                placement(None, None),
                DEFAULT_PER_EXECUTION_ENVIRONMENT_MAX_CONCURRENCY,
                DEFAULT_EXECUTION_ENVIRONMENT_MEMORY_GIB_PER_VCPU,
            ),
            (
                "a placement naming only the per-environment concurrency",
                placement(Some(64), None),
                64,
                DEFAULT_EXECUTION_ENVIRONMENT_MEMORY_GIB_PER_VCPU,
            ),
            (
                "a placement naming only the memory per vCPU",
                placement(None, Some(8.0)),
                DEFAULT_PER_EXECUTION_ENVIRONMENT_MAX_CONCURRENCY,
                8.0,
            ),
            (
                "a placement at the low bound of both ranges",
                placement(Some(1), Some(2.0)),
                1,
                2.0,
            ),
            (
                "a placement at the high bound of both ranges",
                placement(Some(1600), Some(8.0)),
                1600,
                8.0,
            ),
        ];
        for (case, stored, concurrency, memory) in rows {
            let reported = reported_capacity_provider_config(Some(&stored))
                .unwrap_or_else(|| panic!("case {case:?}: a stored placement is reported"));
            let placement = reported.lambda_managed_instances_capacity_provider_config;
            assert_eq!(
                (
                    placement.per_execution_environment_max_concurrency,
                    placement.execution_environment_memory_gi_b_per_v_cpu
                ),
                (Some(concurrency), Some(memory)),
                "case {case:?}: expected the concurrency {concurrency} and the memory {memory} \
                 in effect, got {placement:?}"
            );
            assert_eq!(
                placement.capacity_provider_arn,
                stored
                    .lambda_managed_instances_capacity_provider_config
                    .capacity_provider_arn,
                "case {case:?}: the provider named must be reported exactly as stored"
            );
        }
        assert!(
            reported_capacity_provider_config(None).is_none(),
            "case \"a function that names no capacity provider\": expected no placement at all"
        );
    }

    /// One stored configuration of a function Lambda places on its own fleet, every member of
    /// it stated so the digest below is taken over a whole record rather than an empty one.
    fn function_config() -> FunctionConfig {
        FunctionConfig {
            name: "digest-fn".to_string(),
            role: "arn:aws:iam::000000000000:role/service-role/lambda-exec".to_string(),
            runtime: Some("python3.13".to_string()),
            handler: Some("index.handler".to_string()),
            description: None,
            timeout: 3,
            memory_size: 128,
            package_type: "Zip".to_string(),
            architectures: vec!["x86_64".to_string()],
            environment: None,
            layers: Vec::new(),
            ephemeral_storage_mb: 512,
            tracing_mode: "PassThrough".to_string(),
            kms_key_arn: None,
            code_size: 64,
            code_sha256: Some("Zm9v".to_string()),
            last_modified: "2026-12-01T00:00:00.000+0000".to_string(),
            revision_id: "11111111-1111-4111-8111-111111111111".to_string(),
            vpc_config: None,
            vpc_id: None,
            dead_letter_config: None,
            file_system_configs: Vec::new(),
            image_config: None,
            snap_start_apply_on: None,
            logging_config: None,
            capacity_provider_config: None,
            durable_config: None,
            runtime_config: None,
            accelerator_config: None,
            tenancy_config: None,
            signing_profile_version_arn: None,
            signing_job_arn: None,
        }
    }

    /// RULE: only a function running on Lambda Managed Instances reports a `SnapStart` setting
    /// and a `ConfigSha256`; the digest is of the configuration's content, so it is stable
    /// across reads and changes with any member of it.
    #[test]
    fn only_a_managed_instances_function_carries_a_configuration_digest_and_no_snap_start() {
        let on_fleet = function_config();
        let managed = FunctionConfig {
            capacity_provider_config: Some(placement(None, None)),
            ..on_fleet.clone()
        };

        assert!(
            reports_snap_start(on_fleet.capacity_provider_config.as_ref()),
            "case \"a function on Lambda's own fleet\": expected a SnapStart setting"
        );
        assert!(
            !reports_snap_start(managed.capacity_provider_config.as_ref()),
            "case \"a managed-instances function\": expected no SnapStart setting"
        );
        assert_eq!(
            config_sha256(&on_fleet),
            None,
            "case \"a function on Lambda's own fleet\": expected no ConfigSha256"
        );

        let digest = config_sha256(&managed)
            .unwrap_or_else(|| panic!("a managed-instances function reports a ConfigSha256"));
        assert_eq!(
            config_sha256(&managed).as_deref(),
            Some(digest.as_str()),
            "a second read of one configuration must report the same digest, got {digest}"
        );

        // A change to any member of the configuration changes the digest; a fresh write stamp
        // of the SAME configuration does not, because neither stamp is configuration.
        let rows: Vec<(&str, FunctionConfig, bool)> = vec![
            (
                "the same configuration written again",
                FunctionConfig {
                    last_modified: "2026-01-01T00:00:00.000+0000".to_string(),
                    revision_id: "00000000-0000-4000-8000-000000000000".to_string(),
                    ..managed.clone()
                },
                false,
            ),
            (
                "another memory size",
                FunctionConfig {
                    memory_size: managed.memory_size + 128,
                    ..managed.clone()
                },
                true,
            ),
            (
                "another timeout",
                FunctionConfig {
                    timeout: managed.timeout + 1,
                    ..managed.clone()
                },
                true,
            ),
            (
                "another per-environment concurrency on the placement",
                FunctionConfig {
                    capacity_provider_config: Some(placement(Some(64), None)),
                    ..managed.clone()
                },
                true,
            ),
            (
                "an environment variable added",
                FunctionConfig {
                    environment: Some(
                        [("STAGE".to_string(), "prod".to_string())]
                            .into_iter()
                            .collect(),
                    ),
                    ..managed.clone()
                },
                true,
            ),
        ];
        for (case, changed, differs) in rows {
            let actual = config_sha256(&changed);
            assert_eq!(
                actual.as_deref() != Some(digest.as_str()),
                differs,
                "case {case:?}: expected the digest to {} the one of the configuration it came \
                 from ({digest}), got {actual:?}",
                if differs { "differ from" } else { "match" }
            );
        }
    }
}
