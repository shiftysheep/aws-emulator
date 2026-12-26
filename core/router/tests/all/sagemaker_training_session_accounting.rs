// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the data plane
//! it drives, as
//! `services/service-com-amazonaws-sagemakertrainingsessionruntime-legorouterservice/tests/all/control_plane_accounting_handoff.rs`,
//! with every row and every assertion it carried.
//!
//! Its calls reached the SageMaker control plane and the Training Session Runtime data plane
//! and nothing else, and the runtime crate mounts both over one engine in that suite — so the
//! hand-off it reads needs no service this crate alone assembles.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that needs
//! two services one crate already links costs that budget nothing where it belongs. `automod`
//! declares it as an empty module, which runs no test.
