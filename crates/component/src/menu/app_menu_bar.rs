use crate::beyond_window::ExtendBeyondWindow as _;
use crate::{
    ElementExt as _, InteractiveElementExt as _, Selectable, Sizable,
    actions::{Cancel, SelectLeft, SelectRight},
    button::{Button, ButtonVariants},
    global_state::GlobalState,
    h_flex,
    menu::PopupMenu,
    scroll::ScrollableMask,
};
use gpui::{
    App, AppContext as _, ClickEvent, Context, DismissEvent, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyBinding, Menu, MouseButton, ParentElement, Pixels,
    Rems, Render, Role, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, anchored, deferred, div, prelude::FluentBuilder, px, rems,
};
use gpui_base::TestSupportExt as _;

const CONTEXT: &str = "AppMenuBar";

/// The gap `snap_to_window_with_margin` keeps between an open menu and the window's edges.
const WINDOW_MARGIN: Pixels = px(8.);

/// The gap under a title that its menu opens at, and that `room_below` leaves out.
const MENU_GAP: Rems = rems(0.25);

/// A short window still gets a menu tall enough to scroll through.
const MIN_ROOM: Pixels = px(120.);

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Cancel, Some(CONTEXT)),
        KeyBinding::new("left", SelectLeft, Some(CONTEXT)),
        KeyBinding::new("right", SelectRight, Some(CONTEXT)),
    ]);
}

/// The application menu bar, for Windows and Linux.
pub struct AppMenuBar {
    menus: Vec<Entity<AppMenu>>,
    selected_index: Option<usize>,
    action_context: Option<FocusHandle>,
    accessibility_label: SharedString,
    scroll_handle: ScrollHandle,
    /// The menus changed while one was open: they reload when it closes.
    reload_pending: bool,
}

impl AppMenuBar {
    /// Create a new app menu bar.
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let mut this = Self {
                selected_index: None,
                action_context: None,
                accessibility_label: "Menu bar".into(),
                menus: Vec::new(),
                scroll_handle: ScrollHandle::new(),
                reload_pending: false,
            };
            this.reload(cx);
            this
        })
    }

    /// Reload the menus from the app; with a menu open, once it closes.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if self.is_active() {
            self.reload_pending = true;
            return;
        }
        self.reload_pending = false;
        let menu_bar = cx.entity();
        let menus: Vec<Menu> = GlobalState::global(cx)
            .app_menus()
            .iter()
            .cloned()
            .collect();
        self.menus = menus
            .iter()
            .enumerate()
            .map(|(ix, menu)| AppMenu::new(ix, menu, menu_bar.clone(), cx))
            .collect();
        self.selected_index = None;
        self.action_context = None;
        cx.notify();
    }

    /// Set the bar's name for assistive technology, "Menu bar" by default.
    pub fn set_accessibility_label(
        &mut self,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.accessibility_label = label.into();
        cx.notify();
    }

    fn on_move_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        let Some(selected_index) = self.selected_index else {
            return;
        };

        let new_ix = if selected_index == 0 {
            self.menus.len().saturating_sub(1)
        } else {
            selected_index.saturating_sub(1)
        };
        self.set_selected_index(Some(new_ix), window, cx);
    }

    fn on_move_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        let Some(selected_index) = self.selected_index else {
            return;
        };

        let new_ix = if selected_index + 1 >= self.menus.len() {
            0
        } else {
            selected_index + 1
        };
        self.set_selected_index(Some(new_ix), window, cx);
    }

    fn on_cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        self.set_selected_index(None, window, cx);
    }

    fn set_selected_index(
        &mut self,
        ix: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_index.is_none() && ix.is_some() {
            self.action_context = window.focused(cx);
        } else if ix.is_none() {
            if let Some(action_context) = self.action_context.as_ref() {
                action_context.focus(window, cx);
            }
            self.action_context = None;
        }

        self.selected_index = ix;
        if ix.is_none() && self.reload_pending {
            self.reload(cx);
        }
        cx.notify();
    }

    #[inline]
    fn has_activated_menu(&self) -> bool {
        self.selected_index.is_some()
    }

    /// Whether the user is in the bar: its menus wait to reload until they leave.
    fn is_active(&self) -> bool {
        self.selected_index.is_some()
    }
}

impl Render for AppMenuBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .child(
                h_flex()
                    .id("app-menu-bar")
                    .role(Role::MenuBar)
                    .aria_label(self.accessibility_label.clone())
                    .key_context(CONTEXT)
                    .on_action(cx.listener(Self::on_move_left))
                    .on_action(cx.listener(Self::on_move_right))
                    .on_action(cx.listener(Self::on_cancel))
                    .size_full()
                    .gap_x_1()
                    .overflow_x_scroll()
                    .lock_scroll_axis()
                    .track_scroll(&self.scroll_handle)
                    .test_support()
                    .children(self.menus.clone()),
            )
            .child(ScrollableMask::vertical_wheel(&self.scroll_handle))
    }
}

/// A menu in the menu bar.
pub(super) struct AppMenu {
    menu_bar: Entity<AppMenuBar>,
    ix: usize,
    name: SharedString,
    menu: Menu,
    popup_menu: Option<Entity<PopupMenu>>,
    /// Where the title ends, from its last paint: its menu takes the room below.
    title_bottom: Pixels,

    _subscription: Option<Subscription>,
}

impl AppMenu {
    pub(super) fn new(
        ix: usize,
        menu: &Menu,
        menu_bar: Entity<AppMenuBar>,
        cx: &mut App,
    ) -> Entity<Self> {
        let name = menu.name.clone();
        cx.new(|_| Self {
            ix,
            menu_bar,
            name,
            menu: menu.clone(),
            popup_menu: None,
            title_bottom: Pixels::ZERO,
            _subscription: None,
        })
    }

    /// The height the menu fills before it scrolls; `None` until the title has been painted.
    fn room_below(&self, window: &Window) -> Option<Pixels> {
        let gap = MENU_GAP.to_pixels(window.rem_size());
        (self.title_bottom > Pixels::ZERO).then(|| {
            (window.viewport_size().height - self.title_bottom - gap - WINDOW_MARGIN).max(MIN_ROOM)
        })
    }

    /// Whether this menu's popup is the one the menu bar currently has open.
    fn is_open(&self, cx: &App) -> bool {
        self.menu_bar.read(cx).selected_index == Some(self.ix)
    }

    fn build_popup_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<PopupMenu> {
        let action_context = self.menu_bar.read(cx).action_context.clone();
        let popup_menu = match self.popup_menu.as_ref() {
            None => {
                let items = self.menu.items.clone();
                let name = self.name.clone();
                let context = action_context.clone();
                let popup_menu = PopupMenu::build(window, cx, |menu, window, cx| {
                    menu.accessibility_label(name)
                        .with_menu_items(items, context, window, cx)
                });
                popup_menu.update(cx, |menu, cx| {
                    // Like a context menu, a menu bar menu holds commands, and
                    // its checks are toggles: keep the first command in view.
                    menu.set_opens_on_checked_item(false);
                    menu.set_action_context(action_context.clone(), cx);
                });
                self._subscription =
                    Some(cx.subscribe_in(&popup_menu, window, Self::handle_dismiss));
                self.popup_menu = Some(popup_menu.clone());

                popup_menu
            }
            Some(menu) => {
                menu.update(cx, |menu, cx| {
                    menu.set_action_context(action_context.clone(), cx);
                });
                menu.clone()
            }
        };

        // On every frame, so a window resized with the menu open moves the cap with it.
        if let Some(room) = self.room_below(window) {
            popup_menu.update(cx, |menu, _| menu.set_max_h(room));
        }

        let focus_handle = popup_menu.read(cx).focus_handle(cx);
        if !focus_handle.contains_focused(window, cx) {
            focus_handle.focus(window, cx);
        }

        popup_menu
    }

    fn handle_dismiss(
        &mut self,
        _: &Entity<PopupMenu>,
        _: &DismissEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self._subscription.take();
        self.popup_menu.take();
        self.menu_bar.update(cx, |state, cx| {
            state.on_cancel(&Cancel, window, cx);
        });
    }

    fn handle_trigger_click(
        &mut self,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(event, ClickEvent::Mouse(_)) {
            return;
        }

        self.toggle(window, cx);
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_open = self.is_open(cx);
        _ = self.menu_bar.update(cx, |state, cx| {
            let new_ix = if is_open { None } else { Some(self.ix) };
            state.set_selected_index(new_ix, window, cx);
        });
    }

    fn handle_hover(&mut self, hovered: &bool, window: &mut Window, cx: &mut Context<Self>) {
        if !*hovered {
            return;
        }

        let has_activated_menu = self.menu_bar.read(cx).has_activated_menu();
        if !has_activated_menu {
            return;
        }

        _ = self.menu_bar.update(cx, |state, cx| {
            state.set_selected_index(Some(self.ix), window, cx);
        });
    }
}

impl Render for AppMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_open = self.is_open(cx);
        if !is_open {
            // Moving to another title sends no dismiss: the next open builds the menu afresh.
            self.popup_menu = None;
            self._subscription = None;
        }

        let this = cx.entity();
        div()
            .id(self.ix)
            .relative()
            .on_prepaint(move |bounds, _, cx| {
                this.update(cx, |this, _| this.title_bottom = bounds.bottom());
            })
            .child(
                Button::new("menu")
                    .small()
                    .py_0p5()
                    .compact()
                    .ghost()
                    .role(Role::MenuItem)
                    .label(self.name.clone())
                    .open(is_open)
                    .on_mouse_down(
                        MouseButton::Left,
                        window.listener_for(&cx.entity(), move |this, _, window, cx| {
                            // Stop propagation to avoid dragging the window.
                            window.prevent_default();
                            cx.stop_propagation();
                            this.toggle(window, cx);
                        }),
                    )
                    .on_click(cx.listener(Self::handle_trigger_click)),
            )
            .on_hover(cx.listener(Self::handle_hover))
            .when(is_open, |this| {
                this.child(
                    deferred(
                        anchored()
                            .anchor(gpui::Anchor::TopLeft)
                            .snap_to_window_with_margin(WINDOW_MARGIN)
                            .child(
                                div()
                                    .size_full()
                                    .occlude()
                                    .top(MENU_GAP)
                                    .child(self.build_popup_menu(window, cx)),
                            ),
                    )
                    .extend_beyond_window(cx),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use gpui::TestAppContext;

    struct TestRoot {
        menu_bar: Entity<AppMenuBar>,
        first_focus: FocusHandle,
        second_focus: FocusHandle,
    }

    impl Render for TestRoot {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .child(div().id("first").track_focus(&self.first_focus))
                .child(div().id("second").track_focus(&self.second_focus))
                .child(self.menu_bar.clone())
        }
    }

    #[gpui::test]
    fn preserves_action_context_while_switching_menus(cx: &mut TestAppContext) {
        let (root, cx) = cx.add_window_view(|window, cx| {
            let first_focus = cx.focus_handle();
            let second_focus = cx.focus_handle();
            first_focus.focus(window, cx);

            TestRoot {
                menu_bar: cx.new(|_| AppMenuBar {
                    menus: Vec::new(),
                    selected_index: None,
                    action_context: None,
                    accessibility_label: "Menu bar".into(),
                    scroll_handle: ScrollHandle::new(),
                    reload_pending: false,
                }),
                first_focus,
                second_focus,
            }
        });

        let (menu_bar, first_focus, second_focus) = root.read_with(cx, |root, _| {
            (
                root.menu_bar.clone(),
                root.first_focus.clone(),
                root.second_focus.clone(),
            )
        });

        menu_bar.update_in(cx, |menu_bar, window, cx| {
            menu_bar.set_selected_index(Some(0), window, cx);
            assert_eq!(menu_bar.action_context.as_ref(), Some(&first_focus));

            second_focus.focus(window, cx);
            menu_bar.set_selected_index(Some(1), window, cx);
            assert_eq!(menu_bar.action_context.as_ref(), Some(&first_focus));

            menu_bar.set_selected_index(None, window, cx);
            assert!(menu_bar.action_context.is_none());
            assert_eq!(window.focused(cx).as_ref(), Some(&first_focus));

            second_focus.focus(window, cx);
            menu_bar.set_selected_index(Some(0), window, cx);
            assert_eq!(menu_bar.action_context.as_ref(), Some(&second_focus));
        });
    }

    gpui::actions!(app_menu_bar_test, [Handled, Unhandled]);

    struct BarHost {
        bar: Entity<AppMenuBar>,
        focus: FocusHandle,
    }

    impl Render for BarHost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(
                    div()
                        .id("content")
                        .track_focus(&self.focus)
                        .on_action(|_: &Handled, _, _| {})
                        .size_10(),
                )
                .child(self.bar.clone())
        }
    }

    fn menus(names: &[&str]) -> Vec<Menu> {
        names
            .iter()
            .map(|name| Menu {
                name: name.to_string().into(),
                items: vec![
                    gpui::MenuItem::action("Handled", Handled),
                    gpui::MenuItem::action("Unhandled", Unhandled),
                ],
                disabled: false,
            })
            .collect()
    }

    /// A window with a focused element that handles `Handled`, beside a bar of `names`.
    fn open_bar<'a>(
        names: &[&str],
        cx: &'a mut TestAppContext,
    ) -> (Entity<AppMenuBar>, &'a mut gpui::VisualTestContext) {
        let menus = menus(names);
        cx.update(|cx| {
            crate::init(cx);
            GlobalState::global_mut(cx).set_app_menus(menus);
        });
        let (host, cx) = cx.add_window_view(|window, cx| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            BarHost {
                bar: AppMenuBar::new(cx),
                focus,
            }
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        (host.read_with(cx, |host, _| host.bar.clone()), cx)
    }

    fn redraw(cx: &mut gpui::VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.draw(cx).clear(cx);
        });
    }

    #[gpui::test]
    fn a_reload_waits_for_the_open_menu_to_close(cx: &mut TestAppContext) {
        let (bar, cx) = open_bar(&["File"], cx);
        bar.update_in(cx, |bar, window, cx| {
            bar.set_selected_index(Some(0), window, cx)
        });
        redraw(cx);
        cx.update(|_, cx| GlobalState::global_mut(cx).set_app_menus(menus(&["File", "Edit"])));
        bar.update_in(cx, |bar, window, cx| {
            bar.reload(cx);
            assert_eq!(bar.selected_index, Some(0), "the open menu stays open");
            assert_eq!(bar.menus.len(), 1, "the reload waits");
            bar.set_selected_index(None, window, cx);
            assert_eq!(
                bar.menus.len(),
                2,
                "the reload applies once the menu closes"
            );
        });
    }

    #[cfg(feature = "test-support")]
    #[gpui::test]
    fn a_bar_menu_disables_what_nothing_handles(cx: &mut TestAppContext) {
        let (bar, cx) = open_bar(&["File"], cx);
        bar.update_in(cx, |bar, window, cx| {
            bar.set_selected_index(Some(0), window, cx)
        });
        redraw(cx);
        cx.update(|window, _| {
            let item = |label: &str| {
                gpui_base::test_support::snapshots(window)
                    .into_iter()
                    .find(|item| item.role() == Some(Role::MenuItem) && item.label() == Some(label))
                    .unwrap_or_else(|| panic!("{label} is drawn"))
            };
            assert_ne!(
                item("Handled").disabled(),
                Some(true),
                "the focus handles it"
            );
            assert_eq!(
                item("Unhandled").disabled(),
                Some(true),
                "nothing handles it"
            );
        });
    }
}
