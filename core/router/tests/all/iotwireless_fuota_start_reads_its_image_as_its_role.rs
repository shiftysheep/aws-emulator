// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove the rule that a FUOTA start fetches the task's own firmware image AS the task's
//! own role, so the start is accepted only where the image can be read that way, and every
//! call it made was answered by AWS IoT Wireless, Amazon S3 or IAM — the three the owning
//! crate's own integration target already mounts on one engine, exactly as
//! `core/router/src/lib.rs` mounts them. The suite now lives there, as
//! `services/service-com-amazonaws-iotwireless-iotwireless/tests/all/fuota_start_reads_its_image_as_its_role.rs`,
//! with every row and assertion unchanged, sharing the harness of the sibling
//! `fuota_image_location_decides_the_start` it was the counterpart of here.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget the x86-64
//! release can link.
