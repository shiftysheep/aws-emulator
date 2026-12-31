// SPDX-License-Identifier: CC0-1.0

//! Retired suite — MOVED, consolidated, into the crate whose planes it needs.
//!
//! What it held: that the DS Data feature switch is applied by the CALL that moves it, so the
//! first read after a toggle — `ds:DescribeDirectoryDataAccess` in the control plane, any
//! `ds-data` route in the data plane — already answers for the new position, and that the
//! switch belongs to one directory. Both rules are now graded by
//! `services/service-com-amazonaws-directoryservice-directoryservice-20150416/tests/all/data_access_switch_cycle.rs`,
//! which reads each leg of the cycle ONCE in both planes and keeps a second directory nobody
//! toggles as the control.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures — a binary that does not link blocks every release. This suite needed
//! the Directory Service control and data planes and nothing else, so a suite that needs ONE
//! service's planes belongs in that service's own test binary, beside the suites of this family
//! already there.
//!
//! The file is left without items because the fixer tool set that wrote it can write a file but
//! not remove one. `automod` declares it as an empty module, which runs no test.
