// SPDX-License-Identifier: CC0-1.0

//! The shapes CodeBuild answers with members for that the published model does not
//! declare.
//!
//! Three response shapes carry a member the model snapshot in `smithy-model/` declares
//! nowhere, and that snapshot is kept exactly as shipped (see
//! `smithy-model/LOCAL-ADDITIONS.md`), so those three are declared here instead of beside
//! the shapes rendered from it:
//!
//! * `BuildArtifacts$type`, `$name`, `$path`, `$namespaceType` and `$packaging` — the
//!   destination a build RECORD reports, in the token form the service puts on the wire
//!   ([`crate::state::wire_artifacts_type`], [`crate::state::wire_artifact_token`]). The
//!   snapshot declares `BuildArtifacts` with the location and the checksums only.
//! * `ProjectEnvironment$customEntrypoint` — that the container a provisioned build ran in
//!   was started with CodeBuild's own entrypoint, the agent that runs the buildspec, rather
//!   than the image's. The snapshot declares the member on no shape at all.
//! * `DeleteProjectOutput$webhookDeletedStatus` and
//!   `UpdateProjectOutput$webhookDeletedStatus` — the disposition of the project's webhook
//!   after the call ([`crate::state::webhook_deleted_status`]). The snapshot declares
//!   `DeleteProjectOutput` with no members whatsoever, and `UpdateProjectOutput` with the
//!   project alone.
//!
//! Each is generated, like every other modelled shape, from a model file — the small
//! overlay `smithy-model/local-additions.json`, which restates the members the snapshot
//! declares, with their own targets so every length, enum and required constraint is
//! captured exactly as the snapshot spells it, and adds the ones AWS carries. Nothing about
//! the wire is hand-written: the member names, the shape ids and the constraints all come
//! from that file. A member restated here is judged against the overlay's copy of its
//! target, so the overlay has to carry the WHOLE value set the snapshot declares for an
//! enumerated target: a refresh that widens one widens the overlay with it, which
//! `tests/all/local_model_additions.rs` and `tests/all/refreshed_environment_value_sets.rs`
//! pin from the two sides.
//!
//! One member of that same build environment is restated with a different REQUIREMENT from
//! the snapshot's, for the same reason — the snapshot does not describe what the wire does:
//! `ProjectEnvironment$computeType` is restated with the compute CodeBuild resolves for an
//! environment that names none, where the snapshot marks the member `@required`. A request
//! that omits the member is served, so the requirement the snapshot states is not one the
//! service applies; a value OUTSIDE the declared set is refused exactly as before, by the
//! same validating walk, and every other member of the shape keeps the snapshot's own
//! requirement.
//!
//! The VALUES are not decided here: they are computed from the record being reported, in
//! `crate::state` and the handlers that read it.
//!
//! `tests/all/local_model_additions.rs` pins both halves — the members on the wire, and
//! the overlay against the snapshot it restates, shape by shape.
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, reached as
//! [`crate::service::types_local`]. `types/mod.rs` carries `@generated`, so a model update
//! rewrites it from the model and lists only the modules the generator rendered — which
//! drops a hand-authored module's `mod` line and stops the crate building. The declaration
//! therefore lives in the module the generator does not write, and the file stays here
//! beside the shapes it is rendered with; the generated `shared_types.rs` re-exports these
//! four types, so every module rendered against the snapshot resolves them through
//! `types/mod.rs` as before.
#![allow(unused_imports)]

// The shapes these members target are the MODELLED ones, rendered from the snapshot beside
// the other generated types, reached by their absolute path rather than through `super`
// because this module is declared from `crate::service::types_local` rather than from the
// generated `types/mod.rs`.
use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// The output artifacts of a build RECORD: what a build or batch build reports for the
/// destination it ran with.
#[smithy_macros::smithy(shape = "com.amazonaws.codebuild#BuildArtifacts")]
#[derive(Debug, Clone, Default)]
pub struct BuildArtifacts {
    /// The member the snapshot does not declare: the destination's type in the token form
    /// the service reports it in, `None` for a record that resolved no destination.
    pub r#type: Option<String>,
    pub location: Option<String>,
    pub sha256sum: Option<String>,
    pub md5sum: Option<String>,
    pub override_artifact_name: Option<bool>,
    pub encryption_disabled: Option<bool>,
    pub artifact_identifier: Option<String>,
    pub bucket_owner_access: Option<String>,
    /// The member the snapshot does not declare: the name of the output artifact object
    /// the destination resolved.
    pub name: Option<String>,
    /// The member the snapshot does not declare: the path the output artifact is stored
    /// under, absent for a destination that configures none.
    pub path: Option<String>,
    /// The member the snapshot does not declare: whether the run's id is part of the
    /// artifact's location, in the token form the service reports it in.
    pub namespace_type: Option<String>,
    /// The member the snapshot does not declare: how the output is packaged, in the token
    /// form the service reports it in.
    pub packaging: Option<String>,
}

/// The build environment of a project, and of every build and batch build that reports the
/// environment it was started with or ran in.
#[smithy_macros::smithy(shape = "com.amazonaws.codebuild#ProjectEnvironment")]
#[derive(Debug, Clone, Default)]
pub struct ProjectEnvironment {
    pub r#type: String,
    pub image: String,
    /// The compute an environment RUNS ON. Declared with the value CodeBuild resolves for
    /// an environment that names none, rather than as a member the request has to carry:
    /// an omitted compute is filled in by the service, so the member is non-`Option` here
    /// and every record reports the compute it would run on (see
    /// `smithy-model/LOCAL-ADDITIONS.md`). A value the type does not declare is still
    /// refused by the validating walk, which is what the declared value set is for.
    pub compute_type: String,
    pub compute_configuration: Option<ComputeConfiguration>,
    pub fleet: Option<ProjectFleet>,
    pub environment_variables: Option<Vec<EnvironmentVariable>>,
    pub privileged_mode: Option<bool>,
    pub certificate: Option<String>,
    pub registry_credential: Option<RegistryCredential>,
    pub image_pull_credentials_type: Option<String>,
    pub docker_server: Option<DockerServer>,
    pub host_kernel: Option<String>,
    /// The member the snapshot does not declare: set once an environment has been
    /// provisioned for the build, and absent on a configuration that was never run — and
    /// carried forward with the rest of a build's environment when that build is RESTARTED,
    /// which is what a retry's own recorded answer reports (`crate::ops::retry_build`).
    pub custom_entrypoint: Option<bool>,
}

/// What `DeleteProject` answers with.
#[smithy_macros::smithy(shape = "com.amazonaws.codebuild#DeleteProjectOutput")]
#[derive(Debug, Clone, Default)]
pub struct DeleteProjectOutput {
    /// The member the snapshot does not declare: what the delete did to the project's
    /// webhook.
    pub webhook_deleted_status: Option<String>,
}

/// What `UpdateProject` answers with.
#[smithy_macros::smithy(shape = "com.amazonaws.codebuild#UpdateProjectOutput")]
#[derive(Debug, Clone, Default)]
pub struct UpdateProjectOutput {
    pub project: Option<Project>,
    /// The member the snapshot does not declare: what the update did to the project's
    /// webhook.
    pub webhook_deleted_status: Option<String>,
}
