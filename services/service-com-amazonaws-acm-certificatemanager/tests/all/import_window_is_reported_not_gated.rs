// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty.
//!
//! What `ImportCertificate` does with the validity window the material it carries states is
//! asserted by [`crate::import_admits_only_material_within_its_validity_period`] (which side of
//! the window the serving instant may fall on, and what the chain's own members are held to),
//! by [`crate::import_material_window_against_the_clock`] (the same reading over windows placed
//! against the clock rather than in calendar years) and by
//! [`crate::imported_material_expires_by_the_clock`] (the `EXPIRED` a stored record reaches when
//! the clock passes its own `NotAfter`). This module asserts nothing of its own.
