// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving, over the assembled router, of a rule the crate
//! that owns it already reads over MORE readers.
//!
//! What it held: a wire timestamp handed to the archived-media plane naming the millisecond
//! it is NEAREST to, read on the instants `GetImages` samples and echoes for a window whose
//! bound a client spells with a sub-millisecond fraction, over where in the millisecond that
//! bound sits.
//!
//! That rule is read, over both bounds of the `GetImages` window AND both bounds of the
//! timestamp range `ListFragments` selects on — so over two readers of the one conversion
//! rather than one — in
//! `services/service-com-amazonaws-kinesisvideoarchivedmedia-awsacuityreader/tests/all/wire_timestamp_millisecond_resolution.rs`,
//! the crate that owns the conversion. The same rows this file drove also run, through the
//! control plane and the ingest plane beside that read plane, in
//! `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/tests/all/kinesisvideo_image_timestamps_round_to_the_nearest_millisecond.rs`,
//! whose test target links those three crates and nothing else. Both drive the rule over an
//! archive seeded through a state API rather than over the ingest wire, so nothing this file
//! asserted is unasserted now; the wire ingest itself stays covered by
//! [`crate::kinesisvideo_clip_muxes_the_ingested_fragments`].
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A suite whose rule the owning
//! crate's own test target already reads is where that reach is bought most cheaply. The fixer
//! tool set that wrote this can write a file but not remove one; `automod` declares it as an
//! empty module, which runs no test, and the next change able to delete a path should delete
//! it.
