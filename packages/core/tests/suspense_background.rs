//! While a suspense boundary loads, its content leaves the page but its components live on in the
//! background. These tests check that the page and the components stay right through that.

use dioxus::prelude::*;
use dioxus_core::{
    AttributeValue, ElementId, NoOpMutations, Template, TemplateAttribute, TemplateNode,
    WriteMutations,
};
use rand::{rngs::StdRng, seq::SliceRandom, Rng, SeedableRng};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

/// Never resolves, so the boundary around it loads for as long as it is rendered.
#[component]
fn Suspends() -> Element {
    use_resource(std::future::pending::<()>).suspend()?;
    rsx! {}
}

/// When an outer boundary starts loading, an inner one that is already loading keeps its content.
/// It used to lose track of it, so the content mounted twice and was never removed.
#[test]
fn a_nested_boundary_keeps_its_background_content() {
    thread_local! {
        static OUTER_LOADS: Cell<bool> = const { Cell::new(false) };
        static SHOW_INNER: Cell<bool> = const { Cell::new(true) };
        static LIVE: Cell<i32> = const { Cell::new(0) };
    }

    #[component]
    fn Counted() -> Element {
        use_hook(|| LIVE.set(LIVE.get() + 1));
        use_drop(|| LIVE.set(LIVE.get() - 1));
        rsx! {}
    }

    #[component]
    fn Inner() -> Element {
        rsx! {
            SuspenseBoundary { fallback: |_| rsx! { "inner loading" },
                Counted {}
                Suspends {}
            }
        }
    }

    let mut dom = VirtualDom::new(|| {
        rsx! {
            SuspenseBoundary { fallback: |_| rsx! { "outer loading" },
                div {
                    if SHOW_INNER.get() {
                        Inner {}
                    }
                }
                if OUTER_LOADS.get() {
                    Suspends {}
                }
            }
        }
    });
    let render = |dom: &mut VirtualDom| {
        dom.mark_dirty(ScopeId::APP);
        dom.render_immediate(&mut NoOpMutations);
    };

    dom.rebuild_in_place();
    assert_eq!(LIVE.get(), 1);

    OUTER_LOADS.set(true);
    render(&mut dom);
    render(&mut dom);
    assert_eq!(LIVE.get(), 1);

    SHOW_INNER.set(false);
    render(&mut dom);
    assert_eq!(LIVE.get(), 0);
}

/// A component can render on its own just as its boundary stops loading. It is still in the
/// background then, so it has no elements to update until the boundary puts it back on the page.
#[test]
fn a_component_updates_itself_as_loading_ends() {
    thread_local! {
        static LOADS: Cell<bool> = const { Cell::new(false) };
        static COUNT: Cell<usize> = const { Cell::new(0) };
    }

    #[component]
    fn Counter() -> Element {
        rsx! {
            p { class: "{COUNT.get()}", "{COUNT.get()}" }
        }
    }

    let mut dom = VirtualDom::new(|| {
        rsx! {
            SuspenseBoundary { fallback: |_| rsx! { "loading" },
                Counter {}
                if LOADS.get() {
                    Suspends {}
                }
            }
        }
    });
    let mut page = Page::new(&mut dom);

    // A boundary finds out during a render that it starts or stops loading, and shows it in the next
    LOADS.set(true);
    dom.mark_dirty(ScopeId::APP);
    page.render(&mut dom);
    page.render(&mut dom);
    assert_eq!(page.html(), "loading");

    LOADS.set(false);
    COUNT.set(1);
    dom.mark_all_dirty();
    page.render(&mut dom);
    page.render(&mut dom);
    assert_eq!(page.html(), r#"<p class="1">1</p>"#);
}

/// Applies random changes to a page of keyed components and nested boundaries. After each one, the
/// edits must have built the same page that server rendering gives.
#[test]
fn random_changes_build_the_right_page() {
    for seed in 0..150 {
        let mut rng = StdRng::seed_from_u64(seed);
        STATE.take();
        let mut dom = VirtualDom::new(random_app);
        let mut page = Page::new(&mut dom);

        for step in 0..40 {
            STATE.with_borrow_mut(|state| state.change(&mut rng));
            // Either only the app renders, or every component also renders on its own
            if rng.random() {
                dom.mark_dirty(ScopeId::APP);
            } else {
                dom.mark_all_dirty();
            }
            page.render(&mut dom);
            assert_eq!(
                page.html(),
                dioxus_ssr::render(&dom),
                "seed {seed}, step {step}"
            );
        }
    }
}

thread_local! {
    /// What [`random_app`] and its components render.
    static STATE: RefCell<State> = RefCell::default();
}

#[derive(Clone, Default)]
struct State {
    /// Keys of components outside a list
    keys: [u8; 3],
    boundary_key: u8,
    list: Vec<u8>,
    text: u8,
    show_extra: bool,
    outer_loads: bool,
    inner_loads: bool,
}

impl State {
    /// Changes one to three random parts of the state.
    fn change(&mut self, rng: &mut StdRng) {
        for _ in 0..rng.random_range(1..=3) {
            match rng.random_range(0..10) {
                0..=2 => self.keys[rng.random_range(0..3)] = rng.random_range(0..3),
                3 => self.boundary_key = rng.random_range(0..2),
                4 => self.text = rng.random_range(0..4),
                5 => self.show_extra = !self.show_extra,
                6 | 7 => self.outer_loads = !self.outer_loads,
                8 => self.inner_loads = !self.inner_loads,
                _ => {
                    self.list = (0..6).filter(|_| rng.random()).collect();
                    self.list.shuffle(rng);
                }
            }
        }
    }
}

#[component]
fn Leaf(id: u8) -> Element {
    let State { text, show_extra, .. } = STATE.with_borrow(State::clone);
    rsx! {
        p { class: "{text}",
            "{id}"
            i { title: "{text}", "leaf" }
        }
        if show_extra {
            "extra {id}"
        }
    }
}

#[component]
fn Pair(id: u8) -> Element {
    let State { keys, text, .. } = STATE.with_borrow(State::clone);
    rsx! {
        Leaf { key: "{keys[2]}", id }
        "between {text}"
        Leaf { id: id + 1 }
    }
}

#[component]
fn InnerBoundary(id: u8) -> Element {
    let State { keys, inner_loads, .. } = STATE.with_borrow(State::clone);
    rsx! {
        SuspenseBoundary { fallback: |_| rsx! { u { "inner loading" } },
            Pair { key: "{keys[1]}", id }
            if inner_loads {
                Suspends {}
            }
        }
    }
}

fn random_app() -> Element {
    let State { keys, boundary_key, list, text, outer_loads, .. } = STATE.with_borrow(State::clone);
    rsx! {
        main {
            SuspenseBoundary {
                key: "{boundary_key}",
                fallback: |_| {
                    let text = STATE.with_borrow(|state| state.text);
                    rsx! {
                        em { class: "{text}", "loading {text}" }
                    }
                },
                div { class: "{text}",
                    "{text}"
                    Leaf { key: "{keys[0]}", id: keys[0] }
                    for id in list.clone() {
                        Leaf { key: "{id}", id }
                    }
                }
                for id in list.clone() {
                    Pair { key: "{id}", id }
                }
                section {
                    InnerBoundary { key: "{keys[2]}", id: keys[2] }
                }
                "{text}"
                if outer_loads {
                    Suspends {}
                }
            }
        }
        for id in list {
            Leaf { key: "{id}", id }
        }
        section {
            Pair { key: "{keys[1]}", id: keys[1] }
        }
    }
}

/// A small stand-in for the browser's page. It applies edits, and panics on one that uses an
/// element that isn't there.
struct Page {
    /// Every node ever created. The first one is the page's root.
    nodes: Vec<Node>,
    by_id: HashMap<ElementId, usize>,
    stack: Vec<usize>,
}

struct Node {
    kind: Kind,
    parent: Option<usize>,
    children: Vec<usize>,
}

enum Kind {
    Element { tag: &'static str, attributes: Vec<(&'static str, String)> },
    Text(String),
    Placeholder,
}

impl Page {
    /// Creates the page and builds `dom` on it.
    fn new(dom: &mut VirtualDom) -> Self {
        let mut page = Self { nodes: vec![], by_id: HashMap::new(), stack: vec![] };
        let root = page.create(Kind::Element { tag: "root", attributes: vec![] });
        page.by_id.insert(ElementId(0), root);
        dom.rebuild(&mut page);
        page
    }

    /// Renders `dom` and applies its edits.
    fn render(&mut self, dom: &mut VirtualDom) {
        dom.render_immediate(self);
        assert!(self.stack.is_empty(), "nodes were created but not placed");
    }

    /// The page's HTML, in the form `dioxus_ssr::render` gives.
    fn html(&self) -> String {
        let mut html = String::new();
        for &child in &self.nodes[0].children {
            self.write_html(child, &mut html);
        }
        html
    }

    fn write_html(&self, node: usize, html: &mut String) {
        let Node { kind, children, .. } = &self.nodes[node];
        match kind {
            Kind::Placeholder => {}
            Kind::Text(text) => html.push_str(text),
            Kind::Element { tag, attributes } => {
                html.push_str(&format!("<{tag}"));
                for (name, value) in attributes {
                    html.push_str(&format!(" {name}=\"{value}\""));
                }
                html.push('>');
                for &child in children {
                    self.write_html(child, html);
                }
                html.push_str(&format!("</{tag}>"));
            }
        }
    }

    fn create(&mut self, kind: Kind) -> usize {
        self.nodes
            .push(Node { kind, parent: None, children: vec![] });
        self.nodes.len() - 1
    }

    fn create_from_template(&mut self, template: &TemplateNode) -> usize {
        match template {
            TemplateNode::Text { text } => self.create(Kind::Text(text.to_string())),
            TemplateNode::Dynamic { .. } => self.create(Kind::Placeholder),
            TemplateNode::Element { tag, attrs, children, .. } => {
                let attributes = attrs.iter().filter_map(|attribute| match attribute {
                    TemplateAttribute::Static { name, value, .. } => {
                        Some((*name, value.to_string()))
                    }
                    TemplateAttribute::Dynamic { .. } => None,
                });
                let element = self.create(Kind::Element { tag, attributes: attributes.collect() });
                for child in *children {
                    let child = self.create_from_template(child);
                    self.nodes[child].parent = Some(element);
                    self.nodes[element].children.push(child);
                }
                element
            }
        }
    }

    fn get(&self, id: ElementId) -> usize {
        *self
            .by_id
            .get(&id)
            .unwrap_or_else(|| panic!("no element has {id:?}"))
    }

    fn at_path(&self, root: usize, path: &[u8]) -> usize {
        path.iter()
            .fold(root, |node, &idx| self.nodes[node].children[idx as usize])
    }

    fn pop(&mut self, count: usize) -> Vec<usize> {
        self.stack.split_off(self.stack.len() - count)
    }

    /// Takes a node off the page.
    fn detach(&mut self, node: usize) {
        if let Some(parent) = self.nodes[node].parent.take() {
            self.nodes[parent].children.retain(|&child| child != node);
        }
    }

    /// Puts the last `count` nodes of the stack `offset` places after `anchor`.
    fn insert(&mut self, anchor: usize, count: usize, offset: usize) {
        let parent = self.nodes[anchor].parent.expect("anchor is on the page");
        let new = self.pop(count);
        for &node in &new {
            self.detach(node);
            self.nodes[node].parent = Some(parent);
        }
        let siblings = &mut self.nodes[parent].children;
        let at = siblings.iter().position(|&node| node == anchor).unwrap() + offset;
        siblings.splice(at..at, new);
    }

    fn replace(&mut self, old: usize, count: usize) {
        self.insert(old, count, 0);
        self.detach(old);
    }
}

impl WriteMutations for Page {
    fn append_children(&mut self, id: ElementId, m: usize) {
        let parent = self.get(id);
        for node in self.pop(m) {
            self.nodes[node].parent = Some(parent);
            self.nodes[parent].children.push(node);
        }
    }

    fn assign_node_id(&mut self, path: &'static [u8], id: ElementId) {
        let node = self.at_path(*self.stack.last().unwrap(), path);
        self.by_id.insert(id, node);
    }

    fn create_placeholder(&mut self, id: ElementId) {
        let node = self.create(Kind::Placeholder);
        self.by_id.insert(id, node);
        self.stack.push(node);
    }

    fn create_text_node(&mut self, value: &str, id: ElementId) {
        let node = self.create(Kind::Text(value.to_string()));
        self.by_id.insert(id, node);
        self.stack.push(node);
    }

    fn load_template(&mut self, template: Template, index: usize, id: ElementId) {
        let node = self.create_from_template(&template.roots[index]);
        self.by_id.insert(id, node);
        self.stack.push(node);
    }

    fn replace_node_with(&mut self, id: ElementId, m: usize) {
        self.replace(self.get(id), m);
    }

    fn replace_placeholder_with_nodes(&mut self, path: &'static [u8], m: usize) {
        let root = self.stack[self.stack.len() - m - 1];
        self.replace(self.at_path(root, path), m);
    }

    fn insert_nodes_after(&mut self, id: ElementId, m: usize) {
        self.insert(self.get(id), m, 1);
    }

    fn insert_nodes_before(&mut self, id: ElementId, m: usize) {
        self.insert(self.get(id), m, 0);
    }

    fn set_attribute(
        &mut self,
        name: &'static str,
        _ns: Option<&'static str>,
        value: &AttributeValue,
        id: ElementId,
    ) {
        let node = self.get(id);
        let (Kind::Element { attributes, .. }, AttributeValue::Text(value)) =
            (&mut self.nodes[node].kind, value)
        else {
            panic!("{name} was set on {id:?}, which is not an element");
        };
        attributes.retain(|(existing, _)| *existing != name);
        attributes.push((name, value.clone()));
    }

    fn set_node_text(&mut self, value: &str, id: ElementId) {
        let node = self.get(id);
        let Kind::Text(text) = &mut self.nodes[node].kind else {
            panic!("text was set on {id:?}, which is not a text node");
        };
        *text = value.to_string();
    }

    fn create_event_listener(&mut self, _name: &'static str, _id: ElementId) {}

    fn remove_event_listener(&mut self, _name: &'static str, _id: ElementId) {}

    fn remove_node(&mut self, id: ElementId) {
        self.detach(self.get(id));
    }

    fn push_root(&mut self, id: ElementId) {
        self.stack.push(self.get(id));
    }
}
