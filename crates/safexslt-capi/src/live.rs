//! The LIVE-CONTEXT park.
//!
//! Things a run must be able to reach from HOST C code called DURING it (plus one
//! the ext dispatch itself needs), and this module is the road they ride:
//!
//! * the run's OWN [`TransformContext`] — handed out once by the live-context
//!   channel inside `TransformContext::build`, after its globals ran — so
//!   `xsltApplyOneTemplate` ([`crate::template`]) can run a body into the SAME
//!   result tree at the SAME `ctxt->insert` as the suspended walk;
//! * the INPUT document's copy-IN reverse table (host `xmlNodePtr` → arena
//!   [`NodeId`]), because `contextNode` arrives as a HOST node — every caller of
//!   `xsltApplyOneTemplate` passes `ctxt->node` (templates.c:247,
//!   variables.c:987/:1222, libexslt functions.c:444/:791) — and the engine only
//!   knows arena ids;
//! * the run's RESULT-TREE seam ([`crate::seam::Seam`], ) —
//!   the ext dispatch reaches the twin tables through it to expose
//!   `ctxt->insert` and map a host-created node back to an arena id;
//! * the run's C-side MIRROR context — the
//!   `xsltTransformContextPtr` the ext dispatch hands the host's C callback as
//!   its FIRST argument (transform.c:2905 `function(ctxt, contextNode, cur,
//!   cur->psvi)`). The hook closure is `Send + Sync` and may not CAPTURE the raw
//!   pointer, but it runs on the worker thread that parked it, so the slot is its
//!   reach — exactly the ctx pattern.
//!
//! WHY A THREAD-LOCAL AND NOT AN ARGUMENT. The export takes no context argument,
//! and the channel's sink fires deep inside the engine, so neither can be handed
//! down a call chain. But the ext dispatch and the host's C callback run on the
//! SAME thread as the engine walk — [`safexslt::run_on_deep_stack`] spawns ONE
//! 64 MiB worker for the whole run — so a slot on that thread is
//! exactly the reach both sides need.
//!
//! THE LIFETIME. The context is DROPPED when the run returns, so [`clear`]
//! runs right after `apply_stylesheet_with_opts` returns, INSIDE the worker
//! closure: a slot that outlives the call holds a dangling pointer.
//!
//! WHY RAW POINTERS (ctx/back/mirror) AND AN OWNED CLONE (seam). `TransformContext`
//! is not `Send`/`'static` (it bears `RefCell`s) while the sink is an
//! `Arc<dyn Fn + Send + Sync>`, so those parks hold a `*const c_void` and every
//! reader casts it back for the duration of the run. The caller thread is blocked in the worker's join
//! for that whole time, so no writer races a reader — the same reasoning as
//! for the run's borrows. The SEAM is different: an `Arc<Mutex<Seam>>` IS
//! `Send + 'static`, so [`park_seam`] holds an owned CLONE in a `RefCell` — no raw
//! pointer, no unsafe, and [`clear`] drops the clone before the run ends.

use safexslt::locks::LockAnyway;
use safexslt::tree::NumberMap as HashMap;
use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};

use core::ffi::c_void;

use safexslt::runtime::TransformContext;
use safexslt::tree::NodeId;

use crate::later::Later;
use crate::libxml2::{XmlDoc, XmlNode};
use crate::libxslt::XsltTransformContext;
use crate::seam::Seam;

/// The table from the host's nodes to ours.
#[derive(Clone, Copy)]
enum Back {
    None,
    Table(*const HashMap<usize, NodeId>),
    Later(*const Later<usize, NodeId>),
}

/// What a run parks: the transform context, the input doc's reverse table and the C-side mirror
/// context. All NULL when nothing is parked.
#[derive(Clone, Copy)]
struct Parked {
    ctx: *const c_void,
    back: Back,
    mirror: *const c_void,
}

thread_local! {
    static PARK: Cell<Parked> = const {
        Cell::new(Parked {
            ctx: core::ptr::null(),
            back: Back::None,
            mirror: core::ptr::null(),
        })
    };
}

// The run's RESULT-TREE seam. A SEPARATE thread-local
// from `PARK` because an `Arc<Mutex<Seam>>` is not `Copy` (the `Cell<Parked>`
// above is), and holding the Arc as an owned CLONE is SAFE — no raw pointer.
//
// WHY IT RIDES THE WORKER. The ext dispatch runs on the deep-stack worker
// — the SAME thread the engine walk is on — and must reach the twin tables
// (`Seam::host_node` / `Seam::arena_node` / the pull-back) to expose
// `ctxt->insert` and map a host-created node. The seam is built on the CALLER's
// frame (`crate::apply`), so the worker thread cannot see it by argument; a slot
// on that thread is the reach, exactly as `park_context` does for the context.
// `clear` drops the clone right after the run, so the slot never outlives the run
// and the caller's frame keeps the only other reference.
//
// The first entry is the result's. The others belong to the documents the engine writes in
// between (a variable's tree, an attribute's text, a second result document), innermost
// last, and exist only where host code ran while such a document was written.
thread_local! {
    static SEAMS: RefCell<Vec<Arc<Mutex<Seam>>>> = const { RefCell::new(Vec::new()) };
}

/// The seam of the document the engine is writing now, made on first use for a document
/// of its own. `None` outside a run, or without memory.
pub(crate) fn writing_seam(ctx: &TransformContext<'_>) -> Option<Arc<Mutex<Seam>>> {
    let main = seam_arc()?;
    let mut doc = ctx.output.borrow_mut();
    if !doc.has_mirror() {
        // SAFETY: the seam mirrors this very document, and the engine tells it when the
        // document is complete, which releases it.
        let seam = Arc::new(Mutex::new(unsafe { Seam::over(&doc) }?));
        doc.set_mirror(Some(Arc::new(Mutex::new(crate::seam::SeamHook::new(
            Arc::clone(&seam),
        )))));
        SEAMS.with(|slot| slot.borrow_mut().push(Arc::clone(&seam)));
        seam.lock_anyway().adopt(&doc, ctx.insert.get());
        return Some(seam);
    }
    {
        let mut seam = main.lock_anyway();
        seam.wake(&doc);
        seam.adopt(&doc, ctx.insert.get());
    }
    Some(main)
}

/// Forget the seam of a document that is complete.
pub(crate) fn leave_document(seam: &Arc<Mutex<Seam>>) {
    SEAMS.with(|slot| slot.borrow_mut().retain(|other| !Arc::ptr_eq(other, seam)));
}

/// Park the context the live-context channel hands out.
///
/// This is the sink's WHOLE body — [`crate::apply`] builds an `Arc` of exactly
/// this closure and rides it into `apply_stylesheet_with_opts`. It captures
/// nothing, so it stays `Send + Sync` (the bound on the closure's captures
/// alone); the table it leaves in place is whatever [`park_back`] parked.
///
/// # Safety
///
/// `ctx` is the run's OWN context, alive for the whole run; the caller clears the
/// slot right after the run returns, so nothing reads it afterwards.
pub fn park_context(ctx: &TransformContext<'_>) {
    PARK.with(|slot| {
        let parked = slot.get();
        slot.set(Parked {
            ctx: core::ptr::from_ref(ctx).cast::<c_void>(),
            back: parked.back,
            mirror: parked.mirror,
        });
    });
}

/// Park the input document's copy-IN reverse table for the run (gap (b)): `apply.rs` keeps
/// `CopiedDoc`'s `back` map instead of dropping it with
/// `into_doc()`, and parks it on the worker BEFORE the run so [`arena_node`] can
/// answer a HOST `contextNode` mid-run.
///
/// # Safety
///
/// `back` outlives the run: `apply.rs` owns it on the CALLER's frame and the
/// caller is blocked in the worker's join for the whole run, so no writer races a
/// reader. [`clear`] empties the slot before the frame drops.
pub fn park_back(back: &HashMap<usize, NodeId>) {
    park(Back::Table(back));
}

/// [`park_back`] for a table that is not built yet. It must stay where it is for the run too.
pub(crate) fn park_back_later(back: &Later<usize, NodeId>) {
    park(Back::Later(back));
}

fn park(back: Back) {
    PARK.with(|slot| {
        let parked = slot.get();
        slot.set(Parked {
            ctx: parked.ctx,
            back,
            mirror: parked.mirror,
        });
    });
}

/// Park the run's C-side MIRROR context for the ext dispatch: the
/// `xsltTransformContextPtr` the host's C callback receives as its FIRST argument
/// (transform.c:2905 `function(ctxt, contextNode, cur, cur->psvi)` — the C hands
/// the run's OWN context down, and so does the hook closure this code builds,
/// which reads it back from this slot: the closure is `Send + Sync` and may not
/// CAPTURE the raw pointer, but it runs on the worker thread that parked it, the
/// ctx pattern).
///
/// # Safety
///
/// `ctxt` is the run's OWN mirror context, alive for the whole run: the caller
/// owns it on its frame and is blocked in the worker's join for that time, so no
/// writer races a reader; [`clear`] empties the slot before the frame frees it.
pub fn park_mirror_ctxt(ctxt: *mut XsltTransformContext) {
    PARK.with(|slot| {
        let parked = slot.get();
        slot.set(Parked {
            ctx: parked.ctx,
            back: parked.back,
            mirror: ctxt.cast::<c_void>(),
        });
    });
}

/// The run's parked mirror context, or `None` outside a run (or on the twin's
/// OOM road, which parks nothing here). The hook closure hands it
/// to the host's C callback as `ctxt`.
///
/// # Safety
///
/// The pointer is valid ONLY while the run that parked it is running — the same
/// contract as [`live_context`]: the owner frees the mirror after the join and
/// [`clear`] empties the slot then. A caller that keeps the pointer past the run
/// holds a dangling pointer.
pub unsafe fn mirror_ctxt() -> Option<*mut XsltTransformContext> {
    PARK.with(|slot| {
        let raw = slot.get().mirror;
        if raw.is_null() {
            return None;
        }
        // SAFETY: the contract above — parked by a live run, cleared before it dies.
        Some(raw as *mut XsltTransformContext)
    })
}

/// Park the run's RESULT-TREE seam for the ext dispatch.
/// [`crate::apply`] calls this INSIDE the worker (the ctx/back pattern), so
/// the dispatch — running on that same worker thread — reaches the twin tables
/// through [`seam_arc`]. The slot holds an owned Arc CLONE (safe, no raw pointer);
/// [`clear`] drops it right after the run, so the caller's frame keeps the only
/// other reference and [`Seam::free`] still runs there after the join.
pub fn park_seam(arc: &Arc<Mutex<Seam>>) {
    SEAMS.with(|slot| {
        *slot.borrow_mut() = vec![Arc::clone(arc)];
    });
}

/// The innermost seam (outside a second document: the run's own), or `None` outside a run (or on the twin's OOM road, which runs WITHOUT a
/// seam). The ext dispatch locks it and reads
/// the twin tables; the clone keeps the Seam alive for as long as the caller
/// holds it, so a reader that keeps the Arc past the run is still sound.
pub fn seam_arc() -> Option<Arc<Mutex<Seam>>> {
    SEAMS.with(|slot| slot.borrow().last().cloned())
}

/// Empty both slots — right after the run returns, inside the worker closure. Safe to call when
/// nothing was parked. Also drops the seam's Arc clone, so the slot never outlives the run.
pub fn clear() {
    PARK.with(|slot| {
        slot.set(Parked {
            ctx: core::ptr::null(),
            back: Back::None,
            mirror: core::ptr::null(),
        });
    });
    SEAMS.with(|slot| slot.borrow_mut().clear());
    crate::foreign::clear();
}

/// The run's parked transform context, or `None` outside a run.
///
/// # Safety
///
/// The reference is valid ONLY while the run that parked it is running: the
/// context is dropped when the run returns and [`clear`] empties the slot then.
/// A caller that keeps the reference past the run holds a dangling pointer.
pub unsafe fn live_context<'a>() -> Option<&'a TransformContext<'a>> {
    PARK.with(|slot| {
        let raw = slot.get().ctx;
        if raw.is_null() {
            return None;
        }
        // SAFETY: the contract above — the pointer was parked by a live run and
        // cleared before its context died.
        Some(unsafe { &*raw.cast::<TransformContext<'a>>() })
    })
}

/// The arena node a HOST input node became (the `contextNode`
/// road), or `None` when no run parked the table or the table does not know the
/// node — a node outside the copied input has no arena counterpart, and the
/// caller falls back to the engine's OWN current node (transform.c:3344 hands
/// `ctxt->node` in, which IS the walk's current context node).
///
/// Safe: it only READS the parked table. Attributes and namespace declarations
/// are NOT in it (`_xmlAttr` diverges from `_xmlNode` at offset 80),
/// and a NULL pointer is simply unknown.
pub fn arena_node(host: *mut XmlNode) -> Option<NodeId> {
    if host.is_null() {
        return None;
    }
    PARK.with(|slot| {
        // SAFETY: the contract on [`park_back`] — the table outlives the run and
        // is only read while it does.
        let table = unsafe {
            match slot.get().back {
                Back::None => return None,
                Back::Table(table) => &*table,
                Back::Later(table) => &**table,
            }
        };
        table.get(&(host as usize)).copied()
    })
}

/// The FORWARD exposure of the run's insert point (the mechanism,
/// The fast path): the twin libxml2 node the engine's CURRENT insert
/// (`live_context().insert`) is — [`Seam::host_node`], which mints nothing.
///
/// This is the value the ext-element dispatch writes into `ctxt->insert` before
/// calling the host's C callback (transform.c:2892 `ctxt->insert = insert`,
/// :2905 restores): the callback reads `c->insert` and builds under it
/// (ext_element.c:5 `xmlNewChild(old = c->insert, ...)`). The top-level insert
/// is the result ROOT — never registered in the reverse table, but the
/// FORWARD table carries the doc at index 0 (`Seam::new` seeds `hosts[0]`), and
/// an xmlDoc's first fields are a _xmlNode's (tree.h:553), so the exposure
/// answers the twin doc itself — the C's own top-level insert.
///
/// `None` outside a run (no seam parked, or the twin's OOM road), or for
/// an insert the seam does not carry.
pub fn exposed_insert() -> Option<*mut XmlNode> {
    // SAFETY: the contract on [`live_context`] — the pointer was parked by a
    // live run and cleared before its context dies; the exposure runs on that
    // same worker thread.
    let ctx = unsafe { live_context() }?;
    let arc = writing_seam(ctx)?;
    arc.lock_anyway().host_node(ctx.insert.get())
}

/// The twin of the document the engine is writing now: `ctxt->output` for a callback.
pub(crate) fn exposed_output() -> Option<*mut XmlDoc> {
    // SAFETY: as [`exposed_insert`].
    let arc = writing_seam(unsafe { live_context() }?)?;
    let doc = arc.lock_anyway().doc();
    Some(doc)
}

/// The REVERSE road for a host-moved `ctxt->insert` (the mechanism): map a twin libxml2 node the
/// host put into `ctxt->insert` back to the
/// arena node of the RUN's result tree, through the parked seam's pull-back
/// ([`Seam::pull_back`]). An ALREADY-mapped twin returns its existing id and
/// mints nothing (the fast path); a HOST-created node (`xmlNewChild` under the
/// exposed insert) mints an arena node under its arena parent, registered
/// against the twin it already is. The arena only ever APPENDS, so the
/// suspended walk's ids stay valid.
///
/// `None` outside a run, or for a node the seam cannot map (NULL, a kind
/// outside the arena's node model). A node the seam knows NO PARENT of —
/// detached or of a foreign document — maps to a DETACHED arena node
/// ([`Seam::pull_back`]'s standalone arm); the flush re-parents it once the
/// host moves it into the twin tree. The caller must NOT hold a borrow of the
/// result document across this call — it borrows the run's OWN output mutably
/// for the pull-back window, and the mirror is detached there so no hook
/// re-enters the seam's mutex.
///
/// # Safety
///
/// `host` must be a live node of the run's twin document (or one the host
/// created inside it, or a node of a foreign document the caller owns), alive
/// for the whole call; `ctx` must be the run's OWN context (the one
/// [`park_context`] parked), alive for the whole call.
pub unsafe fn pull_back_result(ctx: &TransformContext<'_>, host: *mut XmlNode) -> Option<NodeId> {
    let arc = writing_seam(ctx)?;
    // SAFETY: see the contract above — `host` is a live twin node of the run's
    // seam and `ctx` is the run's OWN result tree, which the seam mirrors.
    unsafe {
        let mut seam = arc.lock_anyway();
        let mut doc = ctx.output.borrow_mut();
        seam.pull_back(&mut doc, host)
    }
}

/// Bring the engine's writing position up to date after host code ran
/// ([`Seam::sync_insert`]). Nothing happens outside a run.
///
/// # Safety
///
/// `ctx` is the run's own context, and nothing borrows its result document.
pub unsafe fn sync_insert(ctx: &TransformContext<'_>) {
    // Only a document a callback has seen can have changed.
    if !ctx.output.borrow().has_mirror() {
        return;
    }
    let Some(arc) = seam_arc() else {
        return;
    };
    // SAFETY: the contract above; the innermost seam mirrors the document being written.
    unsafe {
        let mut seam = arc.lock_anyway();
        if seam.is_asleep() {
            return;
        }
        seam.sync_insert(&mut ctx.output.borrow_mut(), ctx.insert.get());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::tests::template_style_doc;
    use safexslt::tree::Document;

    /// A run's two parked things answer back; nothing is parked to begin with.
    #[test]
    fn the_slot_starts_empty_and_clear_empties_it() {
        let _alone = crate::apply::tests::lock();
        // SAFETY: no run has parked anything on this thread, so both readers answer
        // None — the contract above holds trivially.
        unsafe {
            assert!(live_context().is_none());
        }
        assert!(arena_node(core::ptr::null_mut()).is_none());
        clear();
    }

    /// Gap (b)'s road: a parked `back` table answers the arena node of a host
    /// pointer, and an unknown pointer (NULL included) answers `None`.
    #[test]
    fn a_parked_back_table_answers_arena_nodes() {
        let mut table = HashMap::default();
        // The addresses stand in for host nodes: the table is keyed by pointer.
        table.insert(0x1000usize, NodeId::new(0, 7));
        park_back(&table);
        assert_eq!(
            arena_node(0x1000usize as *mut XmlNode),
            Some(NodeId::new(0, 7))
        );
        assert_eq!(arena_node(0x2000usize as *mut XmlNode), None);
        assert_eq!(arena_node(core::ptr::null_mut()), None);
        // The context slot is untouched by the table's park (the two ride side by
        // side): still empty here, and cleared below.
        clear();
        assert!(arena_node(0x1000usize as *mut XmlNode).is_none());
    }

    /// Gap (a)'s reader: the parked context comes back, and a run that never fired
    /// the sink (a failing global) leaves the slot empty. The engine comes
    /// from the registry the way [`crate::apply`] gets it — a parsed stylesheet's
    /// compiled half — and `TransformContext::new` is the library road
    /// (runtime.rs:5554).
    #[test]
    fn a_parked_context_comes_back_out_of_the_slot() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: `ctx` is a local this test owns for the whole body, so the parked
        // pointer is live while [`live_context`] reads it; [`clear`] follows before
        // it dies. The style doc is TAKEN by parse and released by
        // `free_stylesheet`; the registry entry keeps the engine alive either way.
        unsafe {
            let style = crate::stylesheet::parse_stylesheet_doc(template_style_doc());
            assert!(!style.is_null());
            let engine =
                crate::stylesheet::lookup_engine(style).expect("a parsed stylesheet is registered");
            let input = Document::new();
            let ctx = TransformContext::new(&engine, &input).expect("a context builds");
            assert!(
                live_context().is_none(),
                "nothing is parked before the sink fires"
            );
            park_context(&ctx);
            let parked = live_context().expect("the parked context comes back");
            // The SAME object, not a copy: the insertion point is the engine's own.
            assert_eq!(parked.insert.get(), ctx.insert.get());
            clear();
            assert!(live_context().is_none(), "clear empties the slot");
            crate::stylesheet::free_stylesheet(style);
        }
    }

    /// The mechanism: the FORWARD exposure answers the twin of the
    /// engine's insert point — the twin doc at the result ROOT (the C's own
    /// top-level insert, hosts[0]) and the node's own twin at a mapped insert —
    /// and the REVERSE fast path returns an already-mapped twin's existing id,
    /// minting nothing. `None` outside a run.
    #[test]
    fn the_exposure_answers_the_twin_of_the_insert_point() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: every document is ours for the whole test; the stylesheet TAKES
        // the style doc and `free_stylesheet` releases it; `ctx`
        // outlives the park and [`crate::live::clear`] runs before it dies. The seam is freed after
        // every read of the twin (the contract).
        unsafe {
            let style = crate::stylesheet::parse_stylesheet_doc(template_style_doc());
            assert!(!style.is_null());
            let engine =
                crate::stylesheet::lookup_engine(style).expect("a parsed stylesheet is registered");
            let input = Document::new();
            let ctx = TransformContext::new(&engine, &input).expect("a context builds");
            let seam = crate::apply::run_seam(Some("1.0")).expect("the twin builds");
            let handle: safexslt::mirror::MirrorHandle = std::sync::Arc::new(
                std::sync::Mutex::new(crate::seam::SeamHook::new(std::sync::Arc::clone(&seam))),
            );
            ctx.output.borrow_mut().set_mirror(Some(handle));
            let root = ctx.output.borrow().root();
            let out_id = ctx.output.borrow_mut().new_element(root, "out");

            // Outside a run: nothing parked → None (the twin's OOM road too,
            // The run proceeds WITHOUT a seam).
            assert!(exposed_insert().is_none());
            assert!(pull_back_result(&ctx, core::ptr::null_mut()).is_none());

            crate::live::park_seam(&seam);
            crate::live::park_context(&ctx);
            // The insert is the ROOT: the twin's root IS the doc (hosts[0],
            // tree.h:553) — the C's own top-level insert.
            let twin_doc = seam.lock().expect("seam lock").doc();
            assert_eq!(exposed_insert(), Some(twin_doc.cast::<XmlNode>()));
            // A MAPPED insert answers the node's own twin — the fast path.
            ctx.insert.set(out_id);
            let twin = seam.lock().expect("seam lock").host_node(out_id);
            assert!(twin.is_some());
            assert_eq!(exposed_insert(), twin);
            // The REVERSE fast path: an already-mapped twin returns its
            // existing id; the arena grows by NOTHING.
            assert!(ctx.output.borrow().children(out_id).is_empty());
            assert_eq!(
                pull_back_result(&ctx, twin.expect("the mapped twin")),
                Some(out_id)
            );
            assert!(ctx.output.borrow().children(out_id).is_empty());

            crate::live::clear();
            // SAFETY: terminal call — the run is over; the twin doc is released
            // by libxml2's own free road.
            seam.lock().expect("seam lock").free();
            drop(seam);
            crate::stylesheet::free_stylesheet(style);
        }
    }

    /// -d-2 part 1's reach: the seam's Arc parks on the worker slot and comes back
    /// as the SAME seam, and `clear` empties it (the ctx/back pattern). The
    /// seam is built by the run glue ([`crate::apply::run_seam`]); no run fires a
    /// hook here, so `free()` is safe on this frame (the contract).
    #[test]
    fn a_parked_seam_comes_back_and_clear_empties_it() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: `run_seam` builds the twin over a fresh libxml2 doc; no hook
        // has fired (no run), and `free()` releases it on this frame before the test
        // ends. `park_seam`/`seam_arc`/`clear` only touch this thread's slot.
        unsafe {
            let arc = crate::apply::run_seam(Some("1.0")).expect("the twin builds");
            assert!(seam_arc().is_none(), "nothing is parked before park_seam");
            park_seam(&arc);
            let back = seam_arc().expect("the parked seam comes back");
            // The SAME seam, not a copy: the clone points at the same allocation.
            assert!(
                Arc::ptr_eq(&back, &arc),
                "the parked seam is the run's seam"
            );
            clear();
            assert!(seam_arc().is_none(), "clear empties the seam slot");
            arc.lock().expect("seam lock").free();
        }
    }

    /// The reach: the mirror context parks on the worker slot and comes
    /// back as the SAME pointer, and `clear` empties it (the ctx pattern).
    /// No reader yet — the hook closure is the first.
    #[test]
    fn a_parked_mirror_context_comes_back_and_clear_empties_it() {
        let _guard = crate::apply::tests::lock();
        // SAFETY: `style` and `ctxt` are locals this test owns for the whole body;
        // `new_transform_context` takes no ownership of either (context.rs:104-106),
        // the mirror is freed on this frame before the test ends, and `clear` runs
        // before any later read (the contract). A NULL input doc is the C's own
        // shape for a context with no source document (context.rs:702).
        unsafe {
            let style = crate::stylesheet::parse_stylesheet_doc(template_style_doc());
            assert!(!style.is_null());
            let ctxt = crate::context::new_transform_context(style, core::ptr::null_mut());
            assert!(!ctxt.is_null(), "the mirror context builds");
            assert!(
                mirror_ctxt().is_none(),
                "nothing is parked before park_mirror_ctxt"
            );
            park_mirror_ctxt(ctxt);
            assert_eq!(mirror_ctxt(), Some(ctxt), "the SAME mirror comes back");
            clear();
            assert!(mirror_ctxt().is_none(), "clear empties the mirror slot");
            crate::context::free_transform_context(ctxt);
            crate::stylesheet::free_stylesheet(style);
        }
    }
}
