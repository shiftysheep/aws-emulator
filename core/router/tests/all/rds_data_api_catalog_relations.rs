// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — its rule MOVED into the crate that owns the engine. It
//! carries no test; the file stays because this crate's layout check refuses an undeclared file
//! under `tests/all/`, and an empty module compiles to nothing.
//!
//! What it held: what a Data API statement reading the SCHEMA of its database is answered with,
//! and what a name qualified by the `public` schema resolves to.
//!
//! Where each half is asserted now:
//!
//! * the `information_schema` half — `information_schema.tables` carrying one row per table or
//!   view with its `table_type` and `table_catalog`, `information_schema.columns` one row per
//!   column at its position, with its declared type and its nullability, a relation nothing
//!   created being in no answer, and a catalog view this emulator does not serve staying the
//!   undefined relation it is (SQLSTATE 42P01) — is
//!   `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/engine_information_schema.rs`,
//!   over a WIDER table than this suite drove: every integer width, the character types with and
//!   without a length, an exact numeric, a boolean, a timestamp and a type of the client's own,
//!   each column's default, and both the simple and the parameterised query forms;
//! * the `public`-qualification half — the qualified spelling naming what the bare name names in
//!   a read, in a column reference, in a subquery, and in the insert, update and delete that
//!   address the relation, each write read back under the other spelling, and the alias row
//!   this suite drove — is that crate's
//!   `tests/all/engine_public_schema_qualification.rs`, which drives it over the cluster's own
//!   Data API door through the mounting `cluster_data_api_and_engine_surfaces.rs` already keeps
//!   (Amazon RDS, the Data API's service, Secrets Manager and AWS KMS on one engine);
//! * that the Data API door and the engine endpoint read ONE volume stays in that crate's
//!   `tests/all/cluster_doors_read_one_volume.rs`.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every service
//! crate of the workspace, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A suite needing only the services the owning crate's own test target already mounts
//! belongs in that target, which is where the project's guidance puts it; nothing it asserted is
//! unasserted.
//!
//! The content is gone rather than the file because this fixer's tool set can write a file but
//! not remove one; the next change able to remove a path should delete it.
