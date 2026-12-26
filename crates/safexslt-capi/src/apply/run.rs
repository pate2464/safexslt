//! One run of the engine for a host program: the input is copied in, the engine gets the hooks through which it
//! reaches the host, and the run happens on a thread with a large stack.

use std::ffi::CStr;
use std::sync::{Arc, Mutex};

use core::ffi::{c_char, c_int, c_void};

use safexslt::compile::Stylesheet;
use safexslt::mirror::MirrorHandle;
use safexslt::parse::ParseOptions;
use safexslt::parse::parser::{SecurityPrefs, install_resource_reader, install_result_writer};
use safexslt::profile::{self, ProfRow};
use safexslt::runtime::{
    ExtRegHook, Globals, HostHooks, LiveContextSink, RunStage, TransformContext,
    apply_stylesheet_with_opts, install_bare_sink, install_log_sink, install_sort_hook,
};
use safexslt::tree::{Document, NodeId};
use safexslt::{Error, Limits, Param};

use super::{
    XSLT_STATE_ERROR, XSLT_STATE_OK, XSLT_STATE_STOPPED, ext_name_registered, params_to_vec,
    parse_options_from_bits,
};
use crate::copyin::copy_in;
use crate::foreign::InputHosts;
use crate::later::Later;
use crate::libxml2::XmlDoc;
use crate::libxslt::XsltTransformContext;
use crate::pump::{Pump, PumpEnd};
use crate::seam::{Seam, SeamHook};
use crate::{errhook, globals, hostext, hostfn, hostio, hostsort, live, loader, secprefs};

/// The input document as the engine sees it, and the way from its nodes to the host's and back.
pub(super) struct Input {
    document: Document,
    /// Our nodes to the host's: the nodes, the attributes and the namespace declarations.
    hosts: InputHosts,
    /// The host's nodes of all three kinds to ours.
    back: Later<usize, NodeId>,
}

impl Input {
    /// Copy the host's document, which stays as it is. None when memory runs out.
    ///
    /// # Safety
    ///
    /// `doc` is a live document.
    pub(super) unsafe fn new(doc: *mut XmlDoc) -> Option<Self> {
        // SAFETY: the contract above.
        let (document, pairs) = unsafe { copy_in(doc) }?.into_pairs();
        let id = document.root().doc;
        // Addresses as numbers: a raw pointer cannot go to another thread.
        let nodes: Vec<usize> = pairs.nodes.into_iter().map(|p| p as usize).collect();
        let attributes = pairs.attributes.into_iter().map(|(id, p)| (id, p as usize));
        let namespaces = pairs.namespaces.into_iter().map(|(id, p)| (id, p as usize));
        let nodes = Arc::new(nodes);
        let attributes: Arc<[(NodeId, usize)]> = attributes.collect();
        let namespaces: Arc<[(NodeId, usize)]> = namespaces.collect();
        let forward = |pairs: &Arc<[(NodeId, usize)]>| {
            let pairs = Arc::clone(pairs);
            Later::new(move || pairs.iter().copied().collect())
        };
        let hosts = (
            id,
            Arc::clone(&nodes),
            forward(&attributes),
            forward(&namespaces),
        );
        let back = Later::new(move || {
            let nodes = (0..).zip(nodes.iter()).filter(|(_, host)| **host != 0);
            let nodes = nodes.map(|(node, &host)| (host, NodeId::new(id, node)));
            let others = attributes.iter().chain(namespaces.iter());
            nodes.chain(others.map(|&(id, host)| (host, id))).collect()
        });
        Some(Input {
            document,
            hosts,
            back,
        })
    }

    /// The input while the host has not started a run yet: C evaluates with no document at all then.
    fn none() -> Self {
        let document = Document::new();
        let id = document.root().doc;
        Input {
            document,
            hosts: (id, Arc::default(), Later::default(), Later::default()),
            back: Later::default(),
        }
    }
}

/// What the transformation context says about a run.
pub(super) struct Settings<'a> {
    options: ParseOptions,
    /// The same options as the host wrote them, for its document loader.
    option_bits: c_int,
    xinclude: bool,
    limits: Limits,
    output_uri: Option<&'a str>,
    params: Vec<Param>,
}

impl<'a> Settings<'a> {
    /// # Safety
    ///
    /// `ctxt` is live, `params` NULL or an array that ends with NULL, `output` NULL or a string that lives for `'a`.
    pub(super) unsafe fn read(
        ctxt: *mut XsltTransformContext,
        params: *const *const c_char,
        output: *const c_char,
    ) -> Self {
        // SAFETY: the contract above.
        unsafe {
            // The first value of a name counts, and those on the context are older (transform.c:6019-6021).
            let mut all = crate::params::lookup_params(ctxt);
            all.append(&mut params_to_vec(params));
            Settings {
                options: parse_options_from_bits((*ctxt).parserOptions),
                option_bits: (*ctxt).parserOptions,
                xinclude: (*ctxt).xinclude != 0,
                limits: Limits {
                    max_depth: (*ctxt).maxTemplateDepth as usize,
                    max_vars: (*ctxt).maxTemplateVars as usize,
                },
                output_uri: (!output.is_null())
                    .then(|| CStr::from_ptr(output).to_str().ok())
                    .flatten(),
                params: all,
            }
        }
    }
}

/// What the profiler found: the table as text, and its rows for the exports that ask later.
#[derive(Default)]
pub(super) struct Profile {
    pub(super) table: Option<String>,
    pub(super) rows: Option<Vec<ProfRow>>,
}

/// Run the engine (transform.c:6012-6037). With `profiled` the profiler's findings come back too.
///
/// The host's functions, elements, loader and error handlers are called on this thread, the one that the host came in
/// on (PHP refuses calls from others), while the engine runs on another.
pub(super) fn run(
    engine: &Stylesheet,
    input: Input,
    ctxt: *mut XsltTransformContext,
    settings: &Settings,
    seam: Option<&Arc<Mutex<Seam>>>,
    profiled: bool,
) -> (Result<Document, Error>, Profile) {
    let Input {
        document: mut input,
        hosts,
        back,
    } = input;
    // The type must be written out: only here can the compiler turn the hook into a trait object.
    let mirror = seam.map(|seam| {
        let mirror: MirrorHandle = Arc::new(Mutex::new(SeamHook::new(Arc::clone(seam))));
        mirror
    });
    let place = Place {
        hosts: &hosts,
        back: &back,
        ctxt: ctxt as usize,
        option_bits: settings.option_bits,
    };
    let ctxt = ctxt as usize;
    place.enter(move |hooks| {
        if profiled {
            profile::set_profile(true);
            profile::arm_table_slot();
        }
        if let Some(seam) = seam {
            live::park_seam(seam);
        }
        let result = apply_stylesheet_with_opts(
            engine,
            &mut input,
            &settings.params,
            settings.limits,
            settings.output_uri,
            settings.options,
            settings.xinclude,
            // The engine asks the host's own preferences through a hook.
            &SecurityPrefs::default(),
            mirror,
            Some(hooks.context),
            Some(hooks.element),
            Some(hostext::build_lookup()),
            Some(secprefs::build_sec_hook()),
            Some(hooks.function),
            Some(hostfn::build_lookup(ctxt)),
            hooks.loader,
            Some(hooks.registered),
        );
        let mut found = Profile::default();
        if profiled {
            profile::set_profile(false);
            found.table = profile::take_table_slot();
            found.rows = profile::take_rows_slot();
        }
        (result, found)
    })
}

/// Let `read` use a context of the engine outside a run: for a parameter that the host gives, or the
/// global variables that it asks for. The state of `ctxt` tells afterwards what was reported.
///
/// None when the engine does not know the stylesheet.
///
/// # Safety
///
/// `ctxt` is live.
pub(crate) unsafe fn outside_run<T: Send>(
    ctxt: *mut XsltTransformContext,
    params: &[Param],
    globals: Globals,
    read: impl FnOnce(&TransformContext<'_>, &InputHosts) -> T + Send,
) -> Option<T> {
    // SAFETY: the contract above.
    let (engine, input, settings) = unsafe {
        let doc = (*ctxt).initialContextDoc;
        let input = if doc.is_null() { None } else { Input::new(doc) };
        (
            crate::stylesheet::lookup_engine((*ctxt).style)?,
            input.unwrap_or_else(Input::none),
            Settings::read(ctxt, core::ptr::null(), core::ptr::null()),
        )
    };
    let place = Place {
        hosts: &input.hosts,
        back: &input.back,
        ctxt: ctxt as usize,
        option_bits: settings.option_bits,
    };
    let (document, hosts, address) = (&input.document, &input.hosts, ctxt as usize);
    let (answer, state) = place.enter(|hooks| {
        let host = HostHooks {
            limits: settings.limits,
            options: settings.options,
            xinclude: settings.xinclude,
            element: Some(hooks.element),
            element_lookup: Some(hostext::build_lookup()),
            security: Some(secprefs::build_sec_hook()),
            function: Some(hooks.function),
            function_lookup: Some(hostfn::build_lookup(address)),
            loader: hooks.loader,
            registered: Some(hooks.registered),
        };
        let ctx = TransformContext::for_host(&engine, document, params, host, globals).ok()?;
        live::park_context(&ctx);
        let answer = read(&ctx, hosts);
        let state = if ctx.is_stopped() {
            XSLT_STATE_STOPPED
        } else if ctx.has_error() {
            XSLT_STATE_ERROR
        } else {
            XSLT_STATE_OK
        };
        Some((answer, state))
    })?;
    // SAFETY: the contract above.
    unsafe {
        // An error does not hide that the run was stopped (xsltutils.c:770-772).
        if state == XSLT_STATE_STOPPED || (*ctxt).state == XSLT_STATE_OK {
            (*ctxt).state = state;
        }
    }
    Some(answer)
}

/// Where the engine works for a host: the input's nodes and the context.
struct Place<'a> {
    hosts: &'a InputHosts,
    back: &'a Later<usize, NodeId>,
    ctxt: usize,
    option_bits: c_int,
}

impl Place<'_> {
    /// Run `work` on another thread, with the ways to the host in place.
    fn enter<T: Send>(&self, work: impl FnOnce(Hooks) -> T + Send) -> T {
        let (pump, end) = Pump::new();
        let end = Arc::new(end);
        let hooks = Hooks::new(self.hosts, self.ctxt, self.option_bits, &end);
        let process = safexslt::capture_run_globals();
        let work = move || {
            safexslt::install_run_globals(&process);
            crate::pump::work_for(Some(Arc::clone(&end)));
            live::park_back_later(self.back);
            crate::foreign::park_input(self.hosts.clone());
            live::park_mirror_ctxt(self.ctxt as *mut XsltTransformContext);
            install_log_sink(Some(Arc::clone(&hooks.errors)));
            install_bare_sink(Some(Arc::clone(&hooks.bare_errors)));
            install_sort_hook(Some(Arc::clone(&hooks.sort)));
            let reader = install_resource_reader(Some(Arc::clone(&hooks.reader)));
            let writer = install_result_writer(Some(Arc::clone(&hooks.writer)));
            // A panic goes on in the caller's thread, after everything here is cleaned up.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(hooks)));
            // This may be the caller's thread: nothing of this run may stay on it.
            install_log_sink(None);
            install_bare_sink(None);
            install_sort_hook(None);
            install_resource_reader(reader);
            install_result_writer(writer);
            live::clear();
            crate::pump::work_for(None);
            end.send_done();
            result
        };
        on_large_stack(&pump, work).unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    }
}

/// Run `work` on a thread with a large stack while this one serves its calls to the host. When no such thread can be
/// had, run it here: a deep recursion needs the stack, most stylesheets don't.
fn on_large_stack<T: Send>(
    pump: &Pump,
    work: impl FnOnce() -> std::thread::Result<T> + Send,
) -> std::thread::Result<T> {
    let job = move || {
        let result = work();
        let good = result.is_ok();
        (result, good)
    };
    crate::worker::run(job, || pump.serve()).unwrap_or_else(|job| {
        pump.set_inline();
        job().0
    })
}

/// The ways from the engine to the host during one run. One without an answer leaves the engine to do what it does
/// for a program that registered nothing.
struct Hooks {
    /// Tells where the context is, and keeps the global variables for `xsltVariableLookup`.
    context: LiveContextSink,
    element: safexslt::runtime::HostExtHook,
    function: safexslt::runtime::HostFnHook,
    sort: safexslt::runtime::HostSortHook,
    /// Only when the host has set a loader: otherwise the engine opens files itself.
    loader: Option<safexslt::runtime::HostDocLoaderHook>,
    registered: ExtRegHook,
    reader: safexslt::parse::parser::ResourceReader,
    writer: safexslt::parse::parser::ResultWriter,
    errors: safexslt::runtime::ErrorSink,
    bare_errors: safexslt::runtime::BareSink,
}

impl Hooks {
    fn new(hosts: &InputHosts, ctxt: usize, option_bits: c_int, end: &Arc<PumpEnd>) -> Self {
        let (id, nodes, attributes, namespaces) = hosts.clone();
        let tables = || (nodes.clone(), attributes.clone(), namespaces.clone());
        let end = || Arc::clone(end);
        let input = hosts.clone();
        let context: LiveContextSink = Arc::new(move |stage, ctx: &TransformContext<'_>| {
            let ctxt = ctxt as *mut XsltTransformContext;
            match stage {
                RunStage::Start => live::park_context(ctx),
                // SAFETY: the context outlives the run.
                RunStage::End => unsafe {
                    (*ctxt).nbKeys = c_int::try_from(ctx.key_count()).unwrap_or(c_int::MAX);
                    globals::make_hash(ctxt);
                    globals::store(ctxt, ctx, &input, ctx.global_snapshot());
                },
            }
        });
        let (n, a, ns) = tables();
        let function = hostfn::build(n, a, ns, id, ctxt, end());
        let (n, a, ns) = tables();
        Hooks {
            context,
            element: hostext::build(nodes.clone(), id, end()),
            function,
            sort: hostsort::build(n, a, ns, id),
            loader: loader::host_loader_set().then(|| loader::build(option_bits, ctxt, end())),
            registered: Arc::new(ext_name_registered),
            reader: hostio::through(end()),
            writer: hostio::writer_through(end()),
            errors: errhook::on_host_thread(errhook::build_error_sink(ctxt), end()),
            bare_errors: errhook::build_bare_sink(ctxt, end()),
        }
    }
}

/// Write the profiler's table to the host's `FILE *` with libxml2's output buffer, which leaves the file open
/// (transform.c:6164-6166), and keep the rows for the exports that ask for them.
///
/// # Safety
///
/// `file` is a live `FILE *`, `ctxt` a live context.
pub(super) unsafe fn save_profile(
    file: *mut c_void,
    ctxt: *mut XsltTransformContext,
    found: Profile,
) {
    // SAFETY: the contract above.
    unsafe {
        if let Some(table) = found.table {
            super::write_profile_table(file, &table);
        }
        if let Some(rows) = found.rows {
            crate::profrows::store(ctxt, rows);
        }
    }
}
