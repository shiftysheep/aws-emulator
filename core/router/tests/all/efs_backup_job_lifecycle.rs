// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of a rule the OWNING crate now pins over a
//! WIDER table, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: a backup of an Amazon EFS file system leaving the non-terminal `CREATED`
//! state for the terminal state the backup came to once the clock made that transition due —
//! `PercentDone` `100.0`, a `CompletionDate`, `BytesTransferred` equal to the size the backup
//! reports, the success message category and no completion still expected — with the recovery
//! point it wrote reaching `COMPLETED` in its vault and listed there, over rows that differ in
//! what the backup was asked to keep beside the data.
//!
//! Who holds that rule now: the AWS Backup crate's own test target, which links that crate
//! alone and drives the whole span of it over FOUR protected-resource types (an EFS file
//! system among them) rather than one —
//! `services/service-com-amazonaws-backup-cryocontrollerusermanager/tests/all/started_job_is_in_flight_for_the_next_request.rs`
//! for the window the start leaves open and the due instant it recorded,
//! `.../backup_job_in_flight_window.rs` for what a client sees inside that window, and
//! `.../backup_job_completes_when_its_backup_is_taken.rs` for every member the settled job and
//! the point it wrote report. Those three were widened by the change that retired this file.
//!
//! What is re-pinned rather than given up: the leg that needed two crates — the recovery point
//! outliving the DELETION of the file system it was taken of, with the source created, read and
//! deleted through Amazon EFS's own wire — is now read in the owning crate, which mounts Amazon
//! EFS beside AWS Backup on one engine and whose test binary no link budget bounds:
//! `services/service-com-amazonaws-backup-cryocontrollerusermanager/tests/all/efs_backup_restore_round_trip.rs`,
//! `a_recovery_point_outlives_the_file_system_it_was_taken_of`.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! second driving of a rule the owning crate pins over a wider table is where that reach is
//! bought most cheaply. It asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
