//! What a host program asks of a running transform: its variables, keys and functions.

use super::*;
use crate::matcher::MatchResult;
use crate::pattern::CompiledPattern;

/// A parameter a host passes to a template: name, namespace, value.
pub type HostParam = (String, Option<String>, Value);

/// Report an error of libxml2's XPath engine that a host's own evaluation runs into.
pub fn report_xpath_error(message: &str) {
    emit_log_entry(&format!("XPath error : {message}"));
}

/// The variables that an expression asks for, as prefix and name. None at all for text that is no expression.
pub fn variables_of(source: &str) -> Vec<(Option<String>, String)> {
    let Ok(expr) = safexslt_xpath::parser::parse(source) else {
        return Vec::new();
    };
    let names = safexslt_xpath::eval::variables_of(&expr);
    let pairs = names.into_iter();
    pairs
        .map(|name| (name.prefix.clone(), name.local.clone()))
        .collect()
}

impl<'a> TransformContext<'a> {
    /// The value of a variable or parameter in scope now: the template's own, else the
    /// global one.
    pub fn host_variable(&self, name: &str, uri: Option<&str>) -> Option<Value> {
        let vars = CtxtVars {
            ctx: self,
            base: self.vars_base.get(),
        };
        vars.find(name, uri)
    }

    /// Take over values of global variables that the run computed. They count like parameters.
    pub fn give_globals(&self, values: impl IntoIterator<Item = (String, Option<String>, Value)>) {
        let values = values.into_iter().map(|(name, ns_uri, value)| UserParam {
            name,
            ns_uri,
            value,
        });
        self.user_params.borrow_mut().extend(values);
    }

    /// Report an error at the current instruction. The run goes on and fails at its end.
    pub fn host_error(&self, text: &str) {
        self.note_fn_log(text);
    }

    /// Call one of the functions XSLT adds to XPath, such as `key` or `document`, the way
    /// an expression with the context node `node` and the prefixes `ns` calls it.
    pub fn call_xslt_function(
        &self,
        name: &str,
        node: NodeId,
        ns: Vec<(String, String)>,
        args: &[Value],
    ) -> Result<Value, EvalError> {
        let registry = FragmentRegistry {
            frags: &self.fragments,
        };
        let view = TreeSet::new(self.input, &registry);
        let fns = CtxtFns::new(self);
        let Some(function) = fns.lookup(name, None) else {
            return Err(EvalError::UnknownFunction(name.to_string()));
        };
        let state = FnState {
            node,
            xslt_node: self.node.get(),
            proximity_position: self.proximity_position.get(),
            context_size: self.context_size.get(),
        };
        self.with_scope(ns.into(), || function.call(&view, &state, args))
    }

    /// Does one of the patterns match `node` (`xsltTestCompMatchList`, pattern.c:1131-1145)? `size` and `position` are
    /// those of the context. The second answer is true when an expression in a pattern failed, which stops the run.
    pub fn host_pattern_matches(
        &self,
        node: NodeId,
        patterns: &[CompiledPattern],
        size: usize,
        position: usize,
    ) -> (bool, bool) {
        let registry = FragmentRegistry {
            frags: &self.fragments,
        };
        let view = TreeSet::new(self.input, &registry);
        let fns = CtxtFns::new(self);
        let vars = CtxtVars {
            ctx: self,
            base: self.vars_base.get(),
        };
        let before = self.stopped.replace(false);
        let answer = crate::matcher::test_comp_match_list_keys(
            &view,
            node,
            self.node.get(),
            patterns,
            size,
            position,
            Some(&vars),
            Some(self),
            Some(&fns),
        );
        let failed = answer.is_err() || self.stopped.get();
        self.stopped.set(before || failed);
        (matches!(answer, Ok(MatchResult::Yes)), failed)
    }

    /// `xsltGetKey` (keys.c:436-490) for the document of the current node.
    pub fn host_key(&self, name: &str, uri: Option<&str>, value: &str) -> Option<Vec<NodeId>> {
        let doc = self.node.get().doc;
        self.get_key(doc, name, uri, value).ok().flatten()
    }

    /// Process one node of any registered tree the way `xsl:apply-templates` does, in
    /// the current mode: `xsltProcessOneNode` for a host.
    pub fn process_node(&self, node: NodeId, params: Vec<HostParam>) -> Result<(), Error> {
        let params: WithParams = params
            .into_iter()
            .map(|(name, ns_uri, value)| StackElem {
                name: name.into(),
                ns_uri: ns_uri.map(Into::into),
                value,
                kind: VarKind::WithParam,
                fragments: Vec::new(),
                chain: Default::default(),
                failed: false,
            })
            .collect::<Vec<_>>()
            .into();
        self.process_one_node(node, &params)
    }
}
