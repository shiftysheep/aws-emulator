// SPDX-License-Identifier: CC0-1.0

//! The declaration of this service's HAND-WRITTEN type modules.
//!
//! WHY THIS MODULE EXISTS. Some of this service's type modules are written by hand rather
//! than rendered from the model snapshot: a request shape whose path label's modelled bound
//! is withheld from the request-boundary constraint walk, so the handler is what judges
//! that label, and a response shape declared from the overlay model beside the snapshot,
//! because AWS answers with a member the snapshot does not declare (each module's own docs
//! say why). What cannot live in `types/mod.rs` is their DECLARATION: that file carries
//! `@generated`, so a model update rewrites it listing exactly the modules the generator
//! rendered and drops every hand-written module's `mod` line from it. The `mod` line lives
//! here instead, in a module the generator does not write, declared from `src/service.rs`
//! — one of the files this crate's scaffold emits once and never regenerates.
//!
//! The module keeps its file where the shapes it belongs with live (a file at a generated
//! path without the `@generated` marker is hand-written, and an update neither overwrites
//! nor deletes one), so the `#[path]` below points back into `types/`. It is re-exported
//! here, so `use crate::service::types_local::*;` in a handler resolves what the model's
//! own rendering does not carry.

/// The instance read request as the request boundary reads it.
#[path = "../types/instance_read_boundary.rs"]
pub mod instance_read_boundary;

#[allow(unused_imports)]
pub use instance_read_boundary::*;

/// The contact read request as the request boundary reads it.
#[path = "../types/contact_read_boundary.rs"]
pub mod contact_read_boundary;

#[allow(unused_imports)]
pub use contact_read_boundary::*;

/// The quick-connect create request as the request boundary reads it: the phone
/// destination's modelled `@pattern` is unsatisfiable as the snapshot spells it, and the
/// member sits inside a NESTED shape, so the whole chain down to it is declared there.
#[path = "../types/quick_connect_boundary.rs"]
pub mod quick_connect_boundary;

#[allow(unused_imports)]
pub use quick_connect_boundary::*;

/// The `ContactFlow` every flow read answers with, declared from the overlay model beside
/// the snapshot so the member the snapshot omits reaches the wire.
#[path = "../types/contact_flow_wire.rs"]
pub mod contact_flow_wire;

#[allow(unused_imports)]
pub use contact_flow_wire::*;

/// The granular access control a security profile read answers with, whose schema and codec
/// are written out member by member because the snapshot declares no shape at all for the
/// data-classification sub-structure the wire carries.
#[path = "../types/granular_access_control_wire.rs"]
pub mod granular_access_control_wire;

#[allow(unused_imports)]
pub use granular_access_control_wire::*;
