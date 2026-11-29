//! Bounds on a module's contract sections, measured before anything decodes them (RFC 002 rule 11).
//!
//! The contract identity of a module is read from its `component-type*` custom sections by a library
//! that decodes them into a package graph and walks that graph recursively. A hostile section can make
//! the walk recurse without end, which aborts the process (found by the `module` fuzz target, PR-55:
//! two packages of one section that each use a type of the other). The section is therefore measured
//! first, by code of florn's that recurses over nothing:
//!
//! - its size is at most [`MAX_SECTION_BYTES`];
//! - the nesting of its types is at most [`MAX_TYPE_DEPTH`]: each type's depth is one more than the
//!   deepest type it refers to, a component or instance type's one more than the deepest of its
//!   declarations, walked in index order with an explicit stack;
//! - the packages it declares depend on one another without a cycle.
//!
//! A section outside a bound is refused with the code a section that does not decode gets.

use wasmparser::{
    ComponentAlias, ComponentDefinedType, ComponentExternalKind, ComponentOuterAliasKind,
    ComponentType, ComponentTypeDeclaration, ComponentTypeRef, ComponentValType,
    InstanceTypeDeclaration, Parser, Payload, TypeBounds,
};

/// The largest contract section accepted: shipped ones are about a kilobyte.
pub const MAX_SECTION_BYTES: usize = 64 * 1024;
/// The deepest nesting of types accepted: shipped ones nest a few levels.
pub const MAX_TYPE_DEPTH: u32 = 32;

/// Measure one contract section; the reason in words when it is outside a bound.
pub fn check(data: &[u8]) -> Result<(), String> {
    if data.len() > MAX_SECTION_BYTES {
        return Err(format!(
            "a contract section of {} bytes; the maximum is {MAX_SECTION_BYTES}",
            data.len()
        ));
    }
    let depth = type_depth(data)?;
    if depth > MAX_TYPE_DEPTH {
        return Err(format!(
            "a contract section whose types nest {depth} deep; the maximum is {MAX_TYPE_DEPTH}"
        ));
    }
    packages_without_a_cycle(data)
}

/// What a declaration adds to a scope's index space of types, and what nests inside it.
enum Item<'a, 'b> {
    Type(&'b ComponentType<'a>),
    Alias(&'b ComponentAlias<'a>),
    /// An import or an export: it defines a type when its reference is to one.
    Ref(&'b ComponentTypeRef),
}

struct Frame<'a, 'b> {
    items: Vec<Item<'a, 'b>>,
    next: usize,
    /// The depth of each type of this scope's index space, in index order.
    types: Vec<u32>,
    /// The deepest thing in this scope.
    deepest: u32,
}

impl<'a, 'b> Frame<'a, 'b> {
    fn new(items: Vec<Item<'a, 'b>>) -> Self {
        Frame {
            items,
            next: 0,
            types: Vec::new(),
            deepest: 0,
        }
    }
    fn define(&mut self, depth: u32) {
        self.types.push(depth);
        self.deepest = self.deepest.max(depth);
    }
    fn at(&self, index: u32) -> u32 {
        self.types.get(index as usize).copied().unwrap_or(0)
    }
    fn value(&self, v: &ComponentValType) -> u32 {
        match v {
            ComponentValType::Primitive(_) => 0,
            ComponentValType::Type(i) => self.at(*i),
        }
    }
}

fn component_items<'a, 'b>(decls: &'b [ComponentTypeDeclaration<'a>]) -> Vec<Item<'a, 'b>> {
    decls
        .iter()
        .filter_map(|d| match d {
            ComponentTypeDeclaration::Type(t) => Some(Item::Type(t)),
            ComponentTypeDeclaration::Alias(a) => Some(Item::Alias(a)),
            ComponentTypeDeclaration::Export { ty, .. } => Some(Item::Ref(ty)),
            ComponentTypeDeclaration::Import(i) => Some(Item::Ref(&i.ty)),
            ComponentTypeDeclaration::CoreType(_) => None,
        })
        .collect()
}

fn instance_items<'a, 'b>(decls: &'b [InstanceTypeDeclaration<'a>]) -> Vec<Item<'a, 'b>> {
    decls
        .iter()
        .filter_map(|d| match d {
            InstanceTypeDeclaration::Type(t) => Some(Item::Type(t)),
            InstanceTypeDeclaration::Alias(a) => Some(Item::Alias(a)),
            InstanceTypeDeclaration::Export { ty, .. } => Some(Item::Ref(ty)),
            InstanceTypeDeclaration::CoreType(_) => None,
        })
        .collect()
}

/// The depth of a type that has no nested declarations, in the scope that holds it.
fn flat_depth(frame: &Frame<'_, '_>, t: &ComponentType<'_>) -> u32 {
    let deepest = match t {
        ComponentType::Defined(d) => match d {
            ComponentDefinedType::Primitive(_)
            | ComponentDefinedType::Flags(_)
            | ComponentDefinedType::Enum(_) => 0,
            ComponentDefinedType::Record(fields) => fields
                .iter()
                .map(|(_, v)| frame.value(v))
                .max()
                .unwrap_or(0),
            ComponentDefinedType::Variant(cases) => cases
                .iter()
                .filter_map(|c| c.ty.as_ref().map(|v| frame.value(v)))
                .max()
                .unwrap_or(0),
            ComponentDefinedType::List(v)
            | ComponentDefinedType::FixedLengthList(v, _)
            | ComponentDefinedType::Option(v) => frame.value(v),
            ComponentDefinedType::Map(k, v) => frame.value(k).max(frame.value(v)),
            ComponentDefinedType::Tuple(vs) => vs.iter().map(|v| frame.value(v)).max().unwrap_or(0),
            ComponentDefinedType::Result { ok, err } => ok
                .iter()
                .chain(err.iter())
                .map(|v| frame.value(v))
                .max()
                .unwrap_or(0),
            ComponentDefinedType::Own(i) | ComponentDefinedType::Borrow(i) => frame.at(*i),
            ComponentDefinedType::Future(v) | ComponentDefinedType::Stream(v) => {
                v.iter().map(|v| frame.value(v)).max().unwrap_or(0)
            }
        },
        ComponentType::Func(f) => f
            .params
            .iter()
            .map(|(_, v)| frame.value(v))
            .chain(f.result.iter().map(|v| frame.value(v)))
            .max()
            .unwrap_or(0),
        ComponentType::Resource { .. } => 0,
        ComponentType::Component(_) | ComponentType::Instance(_) => 0,
    };
    deepest + 1
}

/// The deepest nesting of types in a contract section, walked in index order with no recursion.
fn type_depth(data: &[u8]) -> Result<u32, String> {
    // The sections of the embedded component, each type owned by its payload.
    let mut payloads = Vec::new();
    for payload in Parser::new(0).parse_all(data) {
        payloads.push(payload.map_err(|e| format!("the contract section: {e}"))?);
    }
    let mut top: Frame<'_, '_> = Frame::new(Vec::new());
    let mut types: Vec<ComponentType<'_>> = Vec::new();
    for payload in &payloads {
        if let Payload::ComponentTypeSection(reader) = payload {
            for t in reader.clone() {
                types.push(t.map_err(|e| format!("the contract section: {e}"))?);
            }
        }
    }
    // The top scope's declarations in file order: types, then what the other sections define.
    let mut order: Vec<Item<'_, '_>> = Vec::new();
    let mut next_type = 0usize;
    let mut extra: Vec<ComponentTypeRef> = Vec::new();
    let mut aliases: Vec<ComponentAlias<'_>> = Vec::new();
    for payload in &payloads {
        match payload {
            Payload::ComponentTypeSection(reader) => {
                for _ in 0..reader.count() {
                    order.push(Item::Type(&types[next_type]));
                    next_type += 1;
                }
            }
            Payload::ComponentAliasSection(reader) => {
                for a in reader.clone() {
                    aliases.push(a.map_err(|e| format!("the contract section: {e}"))?);
                }
            }
            Payload::ComponentExportSection(reader) => {
                for e in reader.clone() {
                    let e = e.map_err(|e| format!("the contract section: {e}"))?;
                    if e.kind == ComponentExternalKind::Type {
                        extra.push(ComponentTypeRef::Type(TypeBounds::Eq(e.index)));
                    }
                }
            }
            _ => {}
        }
    }
    // Aliases and exports of the top scope refer to what comes before them; they are placed after the
    // types here, which only ever measures them as shallower than they are not, never deeper.
    for a in &aliases {
        order.push(Item::Alias(a));
    }
    for r in &extra {
        order.push(Item::Ref(r));
    }
    top.items = order;

    let mut stack: Vec<Frame<'_, '_>> = vec![top];
    let mut overall = 0u32;
    while let Some(frame) = stack.last_mut() {
        if frame.next == frame.items.len() {
            let done = stack.pop().expect("a frame");
            let depth = done.deepest + 1;
            overall = overall.max(done.deepest);
            match stack.last_mut() {
                Some(parent) => parent.define(depth),
                None => break,
            }
            continue;
        }
        let item = std::mem::replace(&mut frame.items[frame.next], Item::Ref(&NONE));
        frame.next += 1;
        match item {
            Item::Type(t) => match t {
                ComponentType::Component(decls) => {
                    let nested = Frame::new(component_items(decls));
                    if stack.len() as u32 > MAX_TYPE_DEPTH + 1 {
                        return Ok(stack.len() as u32);
                    }
                    stack.push(nested);
                }
                ComponentType::Instance(decls) => {
                    let nested = Frame::new(instance_items(decls));
                    if stack.len() as u32 > MAX_TYPE_DEPTH + 1 {
                        return Ok(stack.len() as u32);
                    }
                    stack.push(nested);
                }
                flat => {
                    let d = flat_depth(frame, flat);
                    frame.define(d);
                }
            },
            Item::Alias(a) => match a {
                ComponentAlias::Outer {
                    kind: ComponentOuterAliasKind::Type,
                    count,
                    index,
                } => {
                    // `count` scopes out from the one the alias is in.
                    let at = stack.len().checked_sub(1 + *count as usize);
                    let d = at.map(|i| stack[i].at(*index)).unwrap_or(0);
                    stack.last_mut().expect("a frame").define(d);
                }
                ComponentAlias::InstanceExport {
                    kind: ComponentExternalKind::Type,
                    ..
                } => {
                    frame.define(1);
                }
                _ => {}
            },
            Item::Ref(r) => match r {
                ComponentTypeRef::Type(TypeBounds::Eq(i)) => {
                    let d = frame.at(*i);
                    frame.define(d);
                }
                ComponentTypeRef::Type(TypeBounds::SubResource) => frame.define(1),
                _ => {}
            },
        }
    }
    Ok(overall + 1)
}

/// A reference that adds nothing, left in place of an item once it is taken.
static NONE: ComponentTypeRef = ComponentTypeRef::Func(0);

/// The packages a section declares, with the packages each depends on, must not form a cycle: the
/// library's own ordering of them recurses once for each package on a path and never ends on a cycle.
fn packages_without_a_cycle(data: &[u8]) -> Result<(), String> {
    let (resolve, _) = wit_parser::decoding::decode_world(data)
        .map_err(|e| format!("the contract section does not decode: {e:#}"))?;
    let count = resolve.packages.len();
    let mut deps: Vec<Vec<usize>> = Vec::with_capacity(count);
    for (id, _) in resolve.packages.iter() {
        deps.push(resolve.package_direct_deps(id).map(|d| d.index()).collect());
    }
    // Iterative depth-first search: 0 not seen, 1 on the path, 2 done.
    let mut state = vec![0u8; count];
    for start in 0..count {
        if state[start] != 0 {
            continue;
        }
        let mut path: Vec<(usize, usize)> = vec![(start, 0)];
        state[start] = 1;
        while let Some(&mut (node, ref mut at)) = path.last_mut() {
            if let Some(&dep) = deps[node].get(*at) {
                *at += 1;
                match state.get(dep).copied() {
                    Some(1) => {
                        return Err(
                            "the contract section declares packages that depend on one another in a cycle"
                                .into(),
                        );
                    }
                    Some(0) => {
                        state[dep] = 1;
                        path.push((dep, 0));
                    }
                    _ => {}
                }
            } else {
                state[node] = 2;
                path.pop();
            }
        }
    }
    Ok(())
}
