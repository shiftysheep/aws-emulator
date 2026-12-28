// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target can mount, so it now lives in that crate —
//! `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/tests/all/shared_signing_name_routing.rs`,
//! which reads it as it was written here: the same 32-row claim table, the well-formed
//! harness invocation, the dispatch table where every row is answered by the one service that
//! owns its route, and the agent runtime that reads back.
//!
//! It never assembled the whole router — it mounted the AgentCore control and data planes on
//! a router of its own, and the control plane is a dependency of the data plane's crate
//! (`src/state/browser.rs` resolves a browser against it), so both are in that crate's own
//! test closure.
//!
//! Why it moved: this crate's one integration-test target links every service crate of the
//! workspace plus every suite beside this one, and its compiled code has to stay inside the
//! link budget. A suite whose services are a crate's own dependency closure is read there,
//! where it costs that binary nothing.
