use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use serde::Serialize;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{
    Attribute, Block, Expr, ExprCall, ExprCast, ExprMethodCall, ExprUnsafe, FnArg, Generics,
    ImplItemFn, ItemEnum, ItemFn, ItemImpl, ItemStruct, ItemType, ItemUse, Pat, Path, Signature,
    Token, Type, UseTree,
};

const CONTEXT_TYPE_NAMES: &[&str] = &[
    "App",
    "ComponentCx",
    "Context",
    "UpdateCx",
    "ViewCx",
    "Window",
];
const CONVERSION_METHOD_NAMES: &[&str] = &[
    "from",
    "into",
    "into_any",
    "into_any_element",
    "into_element",
    "try_from",
    "try_into",
];

#[derive(Serialize)]
struct Report {
    source: String,
    metrics: Metrics,
}

#[derive(Default, Serialize)]
struct Metrics {
    declared_types: Vec<DeclaredType>,
    explicit_trait_impls: usize,
    derive_requests: usize,
    declared_generic_parameters: usize,
    explicit_generic_arguments: usize,
    task_generic_arguments: usize,
    explicit_context_parameters: usize,
    context_argument_passes: usize,
    explicit_conversion_calls: usize,
    glob_imports: usize,
    module_aliases: usize,
    unsafe_impls: usize,
    unsafe_blocks: usize,
    imports: Vec<String>,
}

#[derive(Serialize)]
struct DeclaredType {
    name: String,
    kind: &'static str,
}

struct MetricsVisitor {
    metrics: Metrics,
}

impl MetricsVisitor {
    fn new() -> Self {
        Self {
            metrics: Metrics::default(),
        }
    }

    fn record_declared_type(&mut self, name: String, kind: &'static str) {
        self.metrics
            .declared_types
            .push(DeclaredType { name, kind });
    }

    fn record_conversion_call(&mut self, name: &str) {
        if CONVERSION_METHOD_NAMES.contains(&name) {
            self.metrics.explicit_conversion_calls += 1;
        }
    }
}

impl<'ast> Visit<'ast> for MetricsVisitor {
    fn visit_generics(&mut self, generics: &'ast Generics) {
        self.metrics.declared_generic_parameters += generics.params.len();
        visit::visit_generics(self, generics);
    }

    fn visit_path(&mut self, path: &'ast Path) {
        for segment in &path.segments {
            if let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments {
                let count = arguments
                    .args
                    .iter()
                    .filter(|argument| !matches!(argument, syn::GenericArgument::Lifetime(_)))
                    .count();
                self.metrics.explicit_generic_arguments += count;
                if segment.ident == "Task" {
                    self.metrics.task_generic_arguments += count;
                }
            }
        }
        visit::visit_path(self, path);
    }

    fn visit_attribute(&mut self, attribute: &'ast Attribute) {
        if attribute.path().is_ident("derive") {
            if let Ok(requests) =
                attribute.parse_args_with(Punctuated::<Path, Token![,]>::parse_terminated)
            {
                self.metrics.derive_requests += requests.len();
            }
        }
        visit::visit_attribute(self, attribute);
    }

    fn visit_item_struct(&mut self, item: &'ast ItemStruct) {
        self.record_declared_type(item.ident.to_string(), "struct");
        visit::visit_item_struct(self, item);
    }

    fn visit_item_enum(&mut self, item: &'ast ItemEnum) {
        self.record_declared_type(item.ident.to_string(), "enum");
        visit::visit_item_enum(self, item);
    }

    fn visit_item_type(&mut self, item: &'ast ItemType) {
        self.record_declared_type(item.ident.to_string(), "type_alias");
        visit::visit_item_type(self, item);
    }

    fn visit_item_impl(&mut self, item: &'ast ItemImpl) {
        if item.trait_.is_some() {
            self.metrics.explicit_trait_impls += 1;
        }
        if item.unsafety.is_some() {
            self.metrics.unsafe_impls += 1;
        }
        visit::visit_item_impl(self, item);
    }

    fn visit_expr_method_call(&mut self, expression: &'ast ExprMethodCall) {
        self.record_conversion_call(&expression.method.to_string());
        visit::visit_expr_method_call(self, expression);
    }

    fn visit_expr_call(&mut self, expression: &'ast ExprCall) {
        if let Expr::Path(path) = expression.func.as_ref() {
            if let Some(segment) = path.path.segments.last() {
                self.record_conversion_call(&segment.ident.to_string());
            }
        }
        visit::visit_expr_call(self, expression);
    }

    fn visit_expr_cast(&mut self, expression: &'ast ExprCast) {
        self.metrics.explicit_conversion_calls += 1;
        visit::visit_expr_cast(self, expression);
    }

    fn visit_expr_unsafe(&mut self, expression: &'ast ExprUnsafe) {
        self.metrics.unsafe_blocks += 1;
        visit::visit_expr_unsafe(self, expression);
    }

    fn visit_item_use(&mut self, item: &'ast ItemUse) {
        collect_use_tree(
            &item.tree,
            &[],
            &mut self.metrics.imports,
            &mut self.metrics.glob_imports,
            &mut self.metrics.module_aliases,
        );
        visit::visit_item_use(self, item);
    }
}

fn collect_use_tree(
    tree: &UseTree,
    prefix: &[String],
    imports: &mut Vec<String>,
    glob_imports: &mut usize,
    module_aliases: &mut usize,
) {
    match tree {
        UseTree::Name(name) => {
            let mut segments = prefix.to_vec();
            segments.push(name.ident.to_string());
            imports.push(segments.join("::"));
        }
        UseTree::Rename(rename) => {
            let mut segments = prefix.to_vec();
            segments.push(rename.ident.to_string());
            imports.push(segments.join("::"));
            *module_aliases += 1;
        }
        UseTree::Glob(_) => {
            let mut segments = prefix.to_vec();
            segments.push("*".to_owned());
            imports.push(segments.join("::"));
            *glob_imports += 1;
        }
        UseTree::Path(path) => {
            let mut segments = prefix.to_vec();
            segments.push(path.ident.to_string());
            collect_use_tree(
                path.tree.as_ref(),
                &segments,
                imports,
                glob_imports,
                module_aliases,
            );
        }
        UseTree::Group(group) => {
            for nested in &group.items {
                collect_use_tree(nested, prefix, imports, glob_imports, module_aliases);
            }
        }
    }
}

#[derive(Default)]
struct ContextCounter {
    explicit_context_parameters: usize,
    context_argument_passes: usize,
}

impl ContextCounter {
    fn measure_signature(&mut self, signature: &Signature, block: Option<&Block>) {
        let mut bindings = BTreeSet::new();
        for input in &signature.inputs {
            let FnArg::Typed(argument) = input else {
                continue;
            };
            if !is_context_type(argument.ty.as_ref()) {
                continue;
            }
            self.explicit_context_parameters += 1;
            if let Some(name) = pattern_identifier(argument.pat.as_ref()) {
                bindings.insert(name);
            }
        }

        if let Some(block) = block {
            let mut counter = ContextArgumentCounter { bindings, count: 0 };
            counter.visit_block(block);
            self.context_argument_passes += counter.count;
        }
    }
}

impl<'ast> Visit<'ast> for ContextCounter {
    fn visit_item_fn(&mut self, item: &'ast ItemFn) {
        self.measure_signature(&item.sig, Some(&item.block));
        visit::visit_item_fn(self, item);
    }

    fn visit_impl_item_fn(&mut self, item: &'ast ImplItemFn) {
        self.measure_signature(&item.sig, Some(&item.block));
        visit::visit_impl_item_fn(self, item);
    }
}

struct ContextArgumentCounter {
    bindings: BTreeSet<String>,
    count: usize,
}

impl<'ast> Visit<'ast> for ContextArgumentCounter {
    fn visit_expr_call(&mut self, expression: &'ast ExprCall) {
        self.count += expression
            .args
            .iter()
            .filter(|argument| expression_is_context_binding(argument, &self.bindings))
            .count();
        visit::visit_expr_call(self, expression);
    }

    fn visit_expr_method_call(&mut self, expression: &'ast ExprMethodCall) {
        self.count += expression
            .args
            .iter()
            .filter(|argument| expression_is_context_binding(argument, &self.bindings))
            .count();
        visit::visit_expr_method_call(self, expression);
    }
}

fn is_context_type(ty: &Type) -> bool {
    match ty {
        Type::Group(group) => is_context_type(group.elem.as_ref()),
        Type::Paren(paren) => is_context_type(paren.elem.as_ref()),
        Type::Reference(reference) => is_context_type(reference.elem.as_ref()),
        Type::Path(path) => path.path.segments.last().is_some_and(|segment| {
            let name = segment.ident.to_string();
            CONTEXT_TYPE_NAMES
                .iter()
                .any(|candidate| *candidate == name)
        }),
        _ => false,
    }
}

fn pattern_identifier(pattern: &Pat) -> Option<String> {
    match pattern {
        Pat::Ident(identifier) => Some(identifier.ident.to_string()),
        Pat::Paren(paren) => pattern_identifier(paren.pat.as_ref()),
        Pat::Type(typed) => pattern_identifier(typed.pat.as_ref()),
        _ => None,
    }
}

fn expression_is_context_binding(expression: &Expr, bindings: &BTreeSet<String>) -> bool {
    match expression {
        Expr::Group(group) => expression_is_context_binding(group.expr.as_ref(), bindings),
        Expr::Paren(paren) => expression_is_context_binding(paren.expr.as_ref(), bindings),
        Expr::Reference(reference) => {
            expression_is_context_binding(reference.expr.as_ref(), bindings)
        }
        Expr::Path(path) => {
            path.qself.is_none()
                && path.path.segments.len() == 1
                && bindings.contains(&path.path.segments[0].ident.to_string())
        }
        _ => false,
    }
}

fn parse_source(path: PathBuf) -> Result<Report, String> {
    let source = fs::read_to_string(&path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    let file = syn::parse_file(&source)
        .map_err(|error| format!("failed to parse {}: {error}", path.display()))?;

    let mut metrics_visitor = MetricsVisitor::new();
    metrics_visitor.visit_file(&file);

    let mut context_counter = ContextCounter::default();
    context_counter.visit_file(&file);
    metrics_visitor.metrics.explicit_context_parameters =
        context_counter.explicit_context_parameters;
    metrics_visitor.metrics.context_argument_passes = context_counter.context_argument_passes;

    Ok(Report {
        source: path.display().to_string(),
        metrics: metrics_visitor.metrics,
    })
}

fn main() -> ExitCode {
    let paths: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    if paths.is_empty() {
        eprintln!("usage: fret-vnext-author-scorecard <rust-source>...");
        return ExitCode::from(2);
    }

    let mut reports = Vec::with_capacity(paths.len());
    for path in paths {
        match parse_source(path) {
            Ok(report) => reports.push(report),
            Err(message) => {
                eprintln!("error: {message}");
                return ExitCode::from(2);
            }
        }
    }

    match serde_json::to_string(&reports) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: failed to serialize scorecard report: {error}");
            ExitCode::from(2)
        }
    }
}
