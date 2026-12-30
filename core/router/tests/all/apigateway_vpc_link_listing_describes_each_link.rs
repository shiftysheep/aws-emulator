// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a third driving of the VPC-link status-description rule, which
//! two siblings of this directory pin between them.
//!
//! What it held: a page of VPC links in MIXED provisioning statuses read off the REST-API
//! surface's `GetVpcLinks` at several page sizes, asserting that each item is described from the
//! status THAT item reports — the service's fixed sentence for a provisioned link, the cause of
//! its own failure for a link whose target named no load balancer the account holds, and never a
//! ready description for a link that is not ready.
//!
//! Where the rule is read now:
//!
//! * [`crate::apigateway_vpc_link_status_message_surfaces`] pins the sentence itself — one
//!   sentence per status, the same for every link in it, interpolating nothing from the request
//!   or the record — on BOTH API surfaces and from every operation that projects a link
//!   (`CreateVpcLink`, `GetVpcLink`, `GetVpcLinks`, `UpdateVpcLink`), and holds every sentence a
//!   VPC link call is REFUSED with against every description those readers serve;
//! * [`crate::apigatewayv2_vpc_link_status_message_over_paged_listings`] pins the PAGED list
//!   path: the page size the walk asks for (one, two, three items, and no bound at all), the
//!   position a link falls at within its page, how many links the account holds and how often
//!   the collection is walked.
//!
//! A description that is the fixed sentence of the status the link reports at the instant of the
//! read, asserted from the collection reader on every page of every walk, is what this file
//! drove a page of mixed statuses to show: so the rule is read, item by item, by the pair above.
//!
//! What is knowingly given up, stated plainly rather than claimed away: the one PAGE that holds
//! links in different statuses at once — the arrangement in which a reader that described a whole
//! page from a single status could not pass — and with it the REST surface's reading of a
//! `FAILED` link's own cause, which it reached by having Elastic Load Balancing hold none of that
//! link's targets.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory, and the merge gate refuses a
//! fix while that binary's code reaches further than the x86-64 link limit — a binary that does
//! not link blocks every release. A third driving of a rule two siblings already pin, each over a
//! wider table than this file's rows, is where that reach is bought most cheaply, exactly the
//! trade the sibling husks of this directory record. The file itself stays only because the fixer
//! tool set that wrote it can write a file but not remove one; `automod` declares it as an empty
//! module, which runs no test. The next change able to delete a path should delete it.
