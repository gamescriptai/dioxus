//! A component with a new key is a new component, wherever it sits: it starts over with fresh state.

use dioxus::prelude::*;
use dioxus_core::{generation, Mutation, NoOpMutations};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
};

thread_local! {
    /// How many times each named [`Probe`] mounted.
    static MOUNTS: RefCell<BTreeMap<&'static str, usize>> = RefCell::default();
}

/// Counts its mounts under `name`.
#[component]
fn Probe(name: &'static str, n: usize) -> Element {
    use_hook(|| MOUNTS.with_borrow_mut(|mounts| *mounts.entry(name).or_default() += 1));
    rsx! {
        div { "{n}" }
    }
}

#[component]
fn KeyedRoot(n: usize) -> Element {
    rsx! {
        Probe { key: "{n}", name: "a component's root", n }
        Probe { name: "sibling of a keyed root", n }
    }
}

#[component]
fn Wrapper(children: Element) -> Element {
    rsx! {
        div { {children} }
    }
}

/// Never resolves, so its suspense boundary keeps its children in the background.
#[component]
fn Suspends() -> Element {
    use_resource(std::future::pending::<()>).suspend()?;
    rsx! {}
}

/// Renders `app` three times and returns how many times each [`Probe`] mounted.
fn mounts_over_three_renders(app: fn() -> Element) -> BTreeMap<&'static str, usize> {
    let mut dom = VirtualDom::new(app);
    dom.rebuild_in_place();
    for _ in 0..2 {
        dom.mark_dirty(ScopeId::APP);
        dom.render_immediate(&mut NoOpMutations);
    }
    MOUNTS.take()
}

#[test]
fn a_new_key_remounts_the_component_wherever_it_sits() {
    let mut mounts = mounts_over_three_renders(|| {
        let n = generation();
        let variable = rsx! {
            Probe { key: "{n}", name: "rsx variable", n }
        };
        rsx! {
            KeyedRoot { n }
            div {
                "a sibling before it"
                Probe { key: "{n}", name: "in an element", n }
                Probe { key: "{n}", name: "in an element, with the same key", n }
            }
            Wrapper {
                Probe { key: "{n}", name: "component's children", n }
            }
            Wrapper {
                div {
                    Probe { key: "{n}", name: "in an element of a component's children", n }
                }
            }
            SuspenseBoundary { fallback: |_| rsx! {},
                Probe { key: "{n}", name: "suspense boundary's children", n }
            }
            SuspenseBoundary { fallback: |_| rsx! { "loading" },
                Probe { key: "{n}", name: "suspended", n }
                Suspends {}
            }
            if true {
                div {
                    Probe { key: "{n}", name: "in an element of an if", n }
                }
            }
            for item in [n] {
                Probe { key: "{item}", name: "list", n }
            }
            {variable}
        }
    });

    // The key belongs to its own component, so the one next to it keeps its state
    assert_eq!(mounts.remove("sibling of a keyed root"), Some(1));
    assert_eq!(mounts.len(), 10);
    assert!(mounts.values().all(|&count| count == 3), "{mounts:#?}");
}

#[test]
fn the_same_key_keeps_the_component() {
    let mounts = mounts_over_three_renders(|| {
        let n = generation();
        let id = "same";
        rsx! {
            div {
                Probe { key: "{id}", name: "in an element", n }
            }
            SuspenseBoundary { fallback: |_| rsx! {},
                Probe { key: "{id}", name: "suspense boundary's children", n }
            }
        }
    });

    assert_eq!(mounts.len(), 2);
    assert!(mounts.values().all(|&count| count == 1), "{mounts:#?}");
}

/// The key is read before the props, so a prop can take the value the key was made from.
#[test]
fn a_prop_can_take_the_value_in_the_key() {
    #[component]
    fn Item(name: String) -> Element {
        rsx! { "{name}" }
    }

    let mut dom = VirtualDom::new(|| {
        let name = "item".to_string();
        rsx! {
            div {
                Item { key: "{name}", name }
            }
        }
    });
    dom.rebuild_in_place();
    assert_eq!(dioxus_ssr::render(&dom), "<div>item</div>");
}

/// A node's element ids are freed when suspense moves it to the background, and other elements take them.
/// Removing the node later must not free them again.
#[test]
fn removing_a_suspended_node_keeps_other_elements_ids() {
    // Every element is static and at the top level, so each id in the edits is one element on the page
    let mut dom = VirtualDom::new(|| {
        let n = generation();
        let id = if n < 3 { "first" } else { "second" };
        rsx! {
            SuspenseBoundary { fallback: |_| rsx! { b { "loading" } },
                Probe { key: "{id}", name: "suspended", n: 0 }
                if (1..8).contains(&n) {
                    Suspends {}
                }
            }
            for row in 0..n.saturating_sub(1) * 4 {
                i { key: "{row}", "row" }
            }
        }
    });

    let mut on_page = BTreeSet::new();
    let mut apply = |edits: Vec<Mutation>| {
        for edit in edits {
            match edit {
                Mutation::LoadTemplate { id, .. } | Mutation::CreatePlaceholder { id } => {
                    assert!(on_page.insert(id), "{id:?} is used by two elements");
                }
                Mutation::ReplaceWith { id, .. } | Mutation::Remove { id } => {
                    assert!(on_page.remove(&id), "{id:?} is not on the page");
                }
                _ => {}
            }
        }
    };
    apply(dom.rebuild_to_vec().edits);
    for _ in 0..10 {
        dom.mark_dirty(ScopeId::APP);
        apply(dom.render_immediate_to_vec().edits);
    }
}
