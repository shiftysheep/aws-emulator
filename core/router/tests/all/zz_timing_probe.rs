// SPDX-License-Identifier: CC0-1.0

//! An EMPTY module: a throwaway timing probe stood here while the Managed Microsoft AD client
//! path was being traced through the STARTED emulator, and what it measured is graded by
//! `ds_started_directory_client_path`, which drives that same path over the started binary and
//! asserts the stage walk and the forwarder representation instead of printing timings.
//!
//! It is a file rather than nothing because the tool set that wrote it can write a file but not
//! remove one, exactly as the neighbouring husks record of themselves. `automod` declares it as
//! an empty module, which runs no test; the next change to touch this directory should delete
//! it.
