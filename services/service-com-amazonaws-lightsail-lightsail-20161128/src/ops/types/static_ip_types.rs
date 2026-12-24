// SPDX-License-Identifier: CC0-1.0

//! `StaticIp`: the static IP a Lightsail account reserved, as AWS reports it.
//!
//! This is the ONE `StaticIp` type of this crate — the shape every reader of a
//! static IP answers with (`GetStaticIp`, `GetStaticIps`) — so what it declares is
//! what this service reports for a reserved address.
//!
//! It is declared here rather than beside the other shared shapes because AWS
//! answers with one member the published model snapshot does not declare, and that
//! snapshot is kept as shipped (see `smithy-model/LOCAL-ADDITIONS.md`):
//!
//! * `tags` — every recorded read of a static IP carries it, as the empty list
//!   rather than as an absent member. The snapshot declares the `TagList` shape it
//!   targets, for the many other Lightsail resources that carry tags, but not the
//!   member on this shape.
//!
//! So the type is generated, like every other modelled shape, from a model file —
//! the small overlay `smithy-model/local-additions.json`, which restates the nine
//! members the snapshot declares, with their own targets so every pattern and value
//! set is captured exactly as the snapshot spells it, and adds the tenth. Nothing
//! about the wire is hand-written: the member names, the shape id and the
//! constraints all come from that file.
//!
//! `tests/all/static_ip_tag_list.rs` pins the member on the wire, through both
//! readers and whether or not the address is attached;
//! `tests/all/static_ip_overlay_model.rs` pins this declaration and the overlay it
//! is rendered from against the snapshot itself.
//!
//! This is also why the `@generated` `shared_types.rs` beside this module declares
//! the shape no longer: a model refresh renders it there from the snapshot alone,
//! without the member. Only a re-export stands there.
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, reached as
//! [`crate::service::types_local`]. `types/mod.rs` carries `@generated`, so a model
//! update rewrites it from the model and lists only the modules the generator
//! rendered — which would drop a hand-authored module's `mod` line and stop the
//! crate building. The declaration therefore lives in the module the generator does
//! not write, and the file stays here beside the shapes it is rendered with.
#![allow(unused_imports)]

// The shapes this one's members target are the MODELLED ones, rendered from the
// snapshot beside the other generated types: only `StaticIp` itself is declared
// here, so its members read and write exactly the types every other shape of this
// crate does. Reached by their absolute path rather than through `super`, because
// this module is declared from `crate::service::types_local` (the module a model
// update does not rewrite) rather than from the generated `types/mod.rs`.
use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// The overlay, read again here so cargo knows this module depends on it.
///
/// `smithy_model!` reads that file during macro expansion, and a file a proc macro
/// reads is invisible to cargo's change detection: without this, an edit to the
/// overlay would leave the already-compiled declaration — and the constraints it
/// validates against — in place. `include_str!` is the read cargo does see.
const _OVERLAY_MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
));

#[smithy_macros::smithy(shape = "com.amazonaws.lightsail#StaticIp")]
#[derive(Debug, Clone, Default)]
pub struct StaticIp {
    pub name: Option<String>,
    pub arn: Option<String>,
    pub support_code: Option<String>,
    pub created_at: Option<::aws_smithy_types::DateTime>,
    pub location: Option<ResourceLocation>,
    pub resource_type: Option<String>,
    pub ip_address: Option<String>,
    pub attached_to: Option<String>,
    pub is_attached: Option<bool>,
    /// The member the snapshot does not declare: the tags the static IP carries.
    /// Reported as the present, empty list by every reader of the record — see
    /// [`crate::state::StoredStaticIp::tags`].
    pub tags: Option<Vec<Tag>>,
}
