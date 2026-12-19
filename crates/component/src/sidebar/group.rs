use std::rc::Rc;

use crate::{
    ActiveTheme, Collapsible, Icon, IconName, h_flex,
    sidebar::{SidebarItem, menu::HeaderStop},
    v_flex,
};
use gpui::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use gpui_base::{LayoutDirection, LogicalStyledExt as _, TestSupportExt as _};

/// A group of items in the [`super::Sidebar`].
#[derive(Clone)]
pub struct SidebarGroup<E: SidebarItem + 'static> {
    label: SharedString,
    suffix: Option<Rc<dyn Fn(&mut Window, &mut App) -> AnyElement + 'static>>,
    collapsed: bool,
    children: Vec<E>,
    disclosure: Option<Disclosure>,
    summary: Option<SharedString>,
}

/// The header's fold control: where the group stands and what a click does.
#[derive(Clone)]
struct Disclosure {
    open: bool,
    on_toggle: Rc<dyn Fn(&mut Window, &mut App)>,
}

impl<E: SidebarItem> SidebarGroup<E> {
    /// Create a new [`SidebarGroup`] with the given label.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            suffix: None,
            collapsed: false,
            children: Vec::new(),
            disclosure: None,
            summary: None,
        }
    }

    /// Makes the header a button that folds the group: `open` is where it stands and `on_toggle` runs when it is
    /// pressed. The caller drops the children of a folded group. This is not the icon-rail [`Collapsible`] state.
    pub fn disclosure(
        mut self,
        open: bool,
        on_toggle: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.disclosure = Some(Disclosure {
            open,
            on_toggle: Rc::new(on_toggle),
        });
        self
    }

    /// Dimmed text after the label of a [`Self::disclosure`] header, shortened to fit. It is the header button's
    /// accessible value: what a folded group holds. Without `disclosure` the header is only its label, and the
    /// summary is not drawn.
    pub fn summary(mut self, summary: impl Into<SharedString>) -> Self {
        let summary = summary.into();
        self.summary = (!summary.is_empty()).then_some(summary);
        self
    }

    /// Set content to show at the end of the group's header, such as a button
    /// that adds an item to the group.
    ///
    /// The label shortens to make room for it. Like the label, it is hidden
    /// while the sidebar is collapsed.
    pub fn suffix<F, S>(mut self, builder: F) -> Self
    where
        F: Fn(&mut Window, &mut App) -> S + 'static,
        S: IntoElement,
    {
        self.suffix = Some(Rc::new(move |window, cx| {
            builder(window, cx).into_any_element()
        }));
        self
    }

    /// Add a child to the sidebar group, the child should implement [`SidebarItem`].
    pub fn child(mut self, child: E) -> Self {
        self.children.push(child);
        self
    }

    /// Add multiple children to the sidebar group.
    ///
    /// See also [`SidebarGroup::child`].
    pub fn children(mut self, children: impl IntoIterator<Item = E>) -> Self {
        self.children.extend(children);
        self
    }
}

impl<E: SidebarItem> Collapsible for SidebarGroup<E> {
    fn is_collapsed(&self) -> bool {
        self.collapsed
    }

    fn collapsed(mut self, collapsed: bool) -> Self {
        self.collapsed = collapsed;
        self
    }
}

impl<E: SidebarItem> SidebarItem for SidebarGroup<E> {
    fn render(
        self,
        id: impl Into<ElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement {
        let id = id.into();

        v_flex()
            .id(id.clone())
            .test_support()
            // Names the menus inside for assistive technology, also while
            // the collapsed sidebar hides the visible label.
            .role(Role::Group)
            .aria_label(self.label.clone())
            .relative()
            .when(!self.collapsed, |this| {
                this.child(
                    h_flex()
                        .flex_row_dir(cx)
                        .flex_shrink_0()
                        .px_2()
                        .rounded(cx.theme().radius)
                        .text_xs()
                        .text_color(cx.theme().sidebar_foreground.opacity(0.7))
                        .h_8()
                        .map(|this| match (self.disclosure, self.suffix) {
                            // The suffix stays outside the button: a control inside a control is not one for a
                            // screen reader, and a press on the suffix must not fold the group.
                            (Some(Disclosure { open, on_toggle }), suffix) => {
                                let header_id = ElementId::from(format!("{id}-header"));
                                let stop = HeaderStop::join(
                                    header_id.clone(),
                                    open,
                                    on_toggle.clone(),
                                    window,
                                    cx,
                                );
                                let button = h_flex()
                                    .id(header_id)
                                    .test_support()
                                    .flex_row_dir(cx)
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .gap_x_1()
                                    .rounded(cx.theme().radius)
                                    .role(Role::Button)
                                    .aria_label(self.label.clone())
                                    .aria_expanded(open)
                                    .when_some(self.summary.clone(), |this, summary| {
                                        this.aria_value(summary)
                                    })
                                    .cursor_pointer()
                                    .hover(|this| this.text_color(cx.theme().sidebar_foreground))
                                    .child(
                                        Icon::new(
                                            match (open, LayoutDirection::global(cx).is_rtl()) {
                                                (true, _) => IconName::ChevronDown,
                                                (false, false) => IconName::ChevronRight,
                                                (false, true) => IconName::ChevronLeft,
                                            },
                                        )
                                        .size_3()
                                        .flex_shrink_0(),
                                    )
                                    .child(
                                        div()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(self.label),
                                    )
                                    .when_some(self.summary, |this, summary| {
                                        this.child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .text_end(cx)
                                                .text_color(
                                                    cx.theme().sidebar_foreground.opacity(0.5),
                                                )
                                                .child(summary),
                                        )
                                    })
                                    .on_click(move |_, window, cx| on_toggle(window, cx));
                                this.gap_2()
                                    .on_children_prepainted(stop.prepainted())
                                    .child(stop.track(button, window, cx))
                                    .when_some(suffix, |this, suffix| {
                                        this.child(
                                            h_flex()
                                                .flex_shrink_0()
                                                .items_center()
                                                .child(suffix(window, cx)),
                                        )
                                    })
                            }
                            (None, Some(suffix)) => this
                                .gap_2()
                                .justify_between()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(self.label),
                                )
                                .child(
                                    h_flex()
                                        .flex_shrink_0()
                                        .items_center()
                                        .child(suffix(window, cx)),
                                ),
                            (None, None) => this.child(self.label),
                        }),
                )
            })
            .child(
                div()
                    .gap_2()
                    .flex_col()
                    .children(self.children.into_iter().enumerate().map(|(ix, child)| {
                        child
                            .collapsed(self.collapsed)
                            .render(format!("{}-{}", id, ix), window, cx)
                            .into_any_element()
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Render, TestAppContext, px};

    use super::*;
    use crate::sidebar::SidebarMenu;

    struct GroupHarness {
        collapsed: bool,
    }

    impl Render for GroupHarness {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().w(px(240.)).child(
                SidebarGroup::<SidebarMenu>::new("A project name long enough to shorten")
                    .suffix(|_, _| div().debug_selector(|| "group-suffix".into()).size(px(16.)))
                    .collapsed(self.collapsed)
                    .render("group", window, cx),
            )
        }
    }

    #[gpui::test]
    fn the_suffix_sits_at_the_end_of_the_header(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let (_, cx) = cx.add_window_view(|_, _| GroupHarness { collapsed: false });
        cx.update(|window, cx| window.draw(cx).clear(cx));

        let suffix = cx
            .debug_bounds("group-suffix")
            .expect("the suffix is drawn in the header");
        assert_eq!(suffix.size.width, px(16.));
        assert!(
            suffix.right() <= px(240.) && suffix.right() > px(220.),
            "a long label leaves the suffix at the end of the header: {suffix:?}"
        );
    }

    #[gpui::test]
    fn a_collapsed_group_hides_the_suffix(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let (_, cx) = cx.add_window_view(|_, _| GroupHarness { collapsed: true });
        cx.update(|window, cx| window.draw(cx).clear(cx));

        assert!(cx.debug_bounds("group-suffix").is_none());
    }

    /// The group label names the menus inside it, also when the collapsed
    /// sidebar hides the label (#2968).
    #[cfg(feature = "test-support")]
    #[gpui::test]
    fn the_group_label_names_its_menus(cx: &mut TestAppContext) {
        use gpui_base::test_support::find;

        cx.update(crate::init);
        for collapsed in [false, true] {
            let (_, cx) = cx.add_window_view(|_, _| GroupHarness { collapsed });
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.update(|window, _| {
                let group = find(window, &[], &"group".into()).expect("group is drawn");
                assert_eq!(group.role(), Some(Role::Group));
                assert_eq!(group.label(), Some("A project name long enough to shorten"));
            });
        }
    }

    /// A header with the fold control, and a suffix that must stay out of it.
    struct FoldHarness {
        open: bool,
        toggles: std::rc::Rc<std::cell::Cell<usize>>,
    }

    impl Render for FoldHarness {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let toggles = self.toggles.clone();
            div().w(px(240.)).child(
                SidebarGroup::<SidebarMenu>::new("Servers")
                    .disclosure(self.open, move |_, _| toggles.set(toggles.get() + 1))
                    .summary(
                        "A long summary of what the folded group holds, which has to be shortened",
                    )
                    .suffix(|_, _| div().debug_selector(|| "fold-suffix".into()).size(px(16.)))
                    .render("fold", window, cx),
            )
        }
    }

    #[cfg(feature = "test-support")]
    #[gpui::test]
    fn a_disclosure_header_folds_on_a_press_and_says_where_it_stands(cx: &mut TestAppContext) {
        use gpui_base::test_support::find;

        cx.update(crate::init);
        let toggles = std::rc::Rc::new(std::cell::Cell::new(0));
        let (_, cx) = cx.add_window_view({
            let toggles = toggles.clone();
            move |_, _| FoldHarness {
                open: false,
                toggles,
            }
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let header = cx.update(|window, _| {
            let header = find(window, &[], &"fold-header".into()).expect("the header is drawn");
            assert_eq!(header.role(), Some(Role::Button));
            assert_eq!(header.label(), Some("Servers"));
            assert_eq!(header.expanded(), Some(false));
            assert!(
                header
                    .value()
                    .is_some_and(|value| value.starts_with("A long summary"))
            );
            header.bounds()
        });
        let suffix = cx.debug_bounds("fold-suffix").expect("the suffix is drawn");
        assert!(
            suffix.left() >= header.right(),
            "the suffix sits beside the button, not inside it: {suffix:?} {header:?}"
        );
        assert!(
            suffix.right() <= px(240.),
            "a long summary does not push the suffix out: {suffix:?}"
        );

        cx.simulate_click(suffix.center(), Default::default());
        assert_eq!(
            toggles.get(),
            0,
            "a press on the suffix is not a press on the header"
        );
        cx.simulate_click(header.center(), Default::default());
        assert_eq!(toggles.get(), 1);
    }

    /// Two groups with fold controls, the first open over a menu and the second folded.
    struct StopsHarness {
        toggles: [std::rc::Rc<std::cell::Cell<usize>>; 2],
    }

    impl Render for StopsHarness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let [first, second] = self.toggles.clone();
            div().w(px(240.)).h(px(400.)).child(
                crate::sidebar::Sidebar::<SidebarGroup<SidebarMenu>>::new("stops")
                    .child(
                        SidebarGroup::new("Servers")
                            .disclosure(true, move |_, _| first.set(first.get() + 1))
                            .child(
                                SidebarMenu::new()
                                    .child(crate::sidebar::SidebarMenuItem::new("One").active(true))
                                    .child(crate::sidebar::SidebarMenuItem::new("Two")),
                            ),
                    )
                    .child(
                        SidebarGroup::new("Tags")
                            .disclosure(false, move |_, _| second.set(second.get() + 1)),
                    ),
            )
        }
    }

    #[gpui::test]
    fn a_header_with_a_fold_control_is_a_stop_of_the_keyboard(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let toggles: [std::rc::Rc<std::cell::Cell<usize>>; 2] = Default::default();
        let (_, cx) = cx.add_window_view({
            let toggles = toggles.clone();
            move |_, _| StopsHarness { toggles }
        });
        let redraw = |cx: &mut gpui::VisualTestContext| {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        redraw(cx);
        redraw(cx);
        let folded = || (toggles[0].get(), toggles[1].get());

        // One Tab stop for the whole sidebar: the menu with the active item.
        cx.update(|window, cx| window.focus_next(cx));
        redraw(cx);
        cx.simulate_keystrokes("up");
        redraw(cx);
        assert_eq!(folded(), (0, 0), "an arrow along the list only moves");
        cx.simulate_keystrokes("right");
        assert_eq!(folded(), (0, 0), "an open header has nothing to open");
        cx.simulate_keystrokes("left");
        assert_eq!(folded(), (1, 0), "Left folds an open header");

        cx.simulate_keystrokes("down down down");
        redraw(cx);
        cx.simulate_keystrokes("left");
        assert_eq!(folded(), (1, 0), "a folded header has nothing to fold");
        cx.simulate_keystrokes("right");
        assert_eq!(folded(), (1, 1), "Right opens a folded header");
        cx.simulate_keystrokes("enter");
        assert_eq!(folded(), (1, 2), "Enter folds or opens either");
    }
}
