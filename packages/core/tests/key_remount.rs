//! A node with a new key is a new node, wherever the key sits: it is replaced, and the components in it
//! start over.

use dioxus::prelude::*;
use dioxus_core::{generation, NoOpMutations};
use std::{cell::RefCell, collections::BTreeMap};

thread_local! {
    /// How many times each named [`Probe`] mounted.
    static MOUNTS: RefCell<BTreeMap<&'static str, usize>> = RefCell::default();
}

/// Counts its mounts under `name`.
#[component]
fn Probe(name: &'static str, n: usize) -> Element {
    use_hook(|| MOUNTS.with_borrow_mut(|mounts| *mounts.entry(name).or_default() += 1));
    rsx! { "{n}" }
}

#[component]
fn KeyedComponentRoot(n: usize) -> Element {
    rsx! {
        Probe { key: "{n}", name: "component as a component's root", n }
    }
}

#[component]
fn KeyedElementRoot(n: usize) -> Element {
    rsx! {
        div { key: "{n}",
            Probe { name: "element as a component's root", n }
        }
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
fn a_new_key_replaces_the_node_wherever_it_sits() {
    let mounts = mounts_over_three_renders(|| {
        let n = generation();
        let variable = rsx! {
            Probe { key: "{n}", name: "rsx variable", n }
        };
        rsx! {
            KeyedComponentRoot { n }
            KeyedElementRoot { n }
            div {
                Probe { key: "{n}", name: "component in an element", n }
            }
            div {
                "a sibling before it"
                p { key: "{n}",
                    Probe { name: "element in an element", n }
                }
            }
            div {
                section { key: "{n}",
                    Wrapper {
                        div {
                            Probe { key: "{n}", name: "in an element of a component's children", n }
                        }
                    }
                }
            }
            Wrapper {
                Probe { key: "{n}", name: "component's children", n }
            }
            SuspenseBoundary { fallback: |_| rsx! {},
                Probe { key: "{n}", name: "suspense boundary's children", n }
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

    assert_eq!(mounts.len(), 10);
    assert!(mounts.values().all(|&count| count == 3), "{mounts:#?}");
}

#[test]
fn a_new_key_replaces_a_suspended_node() {
    let mounts = mounts_over_three_renders(|| {
        let n = generation();
        rsx! {
            SuspenseBoundary { fallback: |_| rsx! { "loading" },
                div { key: "{n}",
                    Probe { name: "suspended", n }
                    Suspends {}
                }
            }
        }
    });

    assert_eq!(mounts["suspended"], 3);
}

#[test]
fn the_same_key_keeps_the_node() {
    let mounts = mounts_over_three_renders(|| {
        let n = generation();
        let id = "same";
        rsx! {
            div {
                Probe { key: "{id}", name: "component in an element", n }
                p { key: "{id}",
                    Probe { name: "element in an element", n }
                }
            }
            SuspenseBoundary { fallback: |_| rsx! {},
                Probe { key: "{id}", name: "suspense boundary's children", n }
            }
        }
    });

    assert_eq!(mounts.len(), 3);
    assert!(mounts.values().all(|&count| count == 1), "{mounts:#?}");
}

/// What the renderer gets: the old element goes and a new one takes its place.
#[test]
fn a_new_key_replaces_the_element_in_the_dom() {
    let mut dom = VirtualDom::new(|| {
        let n = generation();
        rsx! {
            div {
                p { key: "{n}", "text" }
            }
        }
    });
    dom.rebuild_in_place();
    dom.mark_dirty(ScopeId::APP);
    let edits = dom.render_immediate_to_vec().edits;
    assert!(
        edits
            .iter()
            .any(|edit| matches!(edit, dioxus_core::Mutation::ReplaceWith { .. })),
        "{edits:#?}"
    );
    assert_eq!(dioxus_ssr::render(&dom), "<div><p>text</p></div>");
}
