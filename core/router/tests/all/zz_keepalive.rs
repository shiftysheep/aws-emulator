// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty.
//!
//! This file held a diagnostic that read a cluster's published Kubernetes API over a
//! connection it KEPT OPEN — two requests on one connection, each answer framed by its
//! own `content-length` — while the stall this fix is for was being located. The
//! framing it found correct is the HTTP server's rather than this emulator's, and the
//! address it read is pinned by `eks_published_kubeconfig_is_usable_and_audited.rs`
//! beside it.
//!
//! This test binary links every service crate and every suite of this directory and
//! stands at its link ceiling, so no further suite is added to it here.
