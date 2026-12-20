use std::collections::HashMap;

use crate::beyond_window::ExtendBeyondWindow as _;
use crate::{
    ElementExt as _, InteractiveElementExt as _, Selectable, Sizable,
    actions::{Cancel, Confirm, SelectDown, SelectLeft, SelectRight, SelectUp},
    button::{Button, ButtonVariants},
    global_state::GlobalState,
    h_flex,
    menu::PopupMenu,
    scroll::ScrollableMask,
};
use gpui::{
    App, AppContext as _, ClickEvent, Context, DismissEvent, Entity, FocusHandle, Focusable,
    Global, InteractiveElement as _, IntoElement, KeyBinding, KeyDownEvent, KeystrokeEvent, Menu,
    MouseButton, ParentElement, Pixels, Rems, Render, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window, WindowId, anchored,
    deferred, div, prelude::FluentBuilder, px, rems,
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
        KeyBinding::new("down", SelectDown, Some(CONTEXT)),
        KeyBinding::new("up", SelectUp, Some(CONTEXT)),
        KeyBinding::new("enter", Confirm { secondary: false }, Some(CONTEXT)),
    ]);
    if !cx.has_global::<MenuBars>() {
        cx.set_global(MenuBars::default());
        // Before any key binding, so Alt and F10 reach the bar wherever the focus is in the window.
        cx.intercept_keystrokes(on_keystroke).detach();
    }
}

/// Each window's menu bar, so Alt and F10 reach it wherever the focus is.
#[derive(Default)]
struct MenuBars(HashMap<WindowId, WeakEntity<AppMenuBar>>);

impl Global for MenuBars {}

fn bar_of(window: &Window, cx: &App) -> Option<Entity<AppMenuBar>> {
    let bar = cx
        .try_global::<MenuBars>()?
        .0
        .get(&window.window_handle().window_id())?
        .upgrade()?;
    // A bar kept alive but no longer drawn must not take the keyboard.
    window
        .is_action_available_in(&Cancel, &bar.read(cx).focus_handle, cx)
        .then_some(bar)
}

/// A dialog or sheet keeps the keyboard; the bar behind it stays out of the way.
fn has_modal(window: &Window, cx: &App) -> bool {
    crate::root::WindowState::try_read(window, cx).is_some_and(|state| {
        state.active_sheet.is_some() || state.active_dialogs.iter().any(|d| !d.closing)
    })
}

/// A lone Alt or F10 takes the bar, and Alt with a mnemonic opens a menu, as on Windows.
fn on_keystroke(event: &KeystrokeEvent, window: &mut Window, cx: &mut App) {
    if has_modal(window, cx) {
        return;
    }
    let Some(bar) = bar_of(window, cx) else {
        return;
    };
    let keystroke = &event.keystroke;
    let modifiers = &keystroke.modifiers;
    let key = keystroke.key.as_str();
    let bare = !(modifiers.control || modifiers.alt || modifiers.shift || modifiers.platform);
    // GPUI sends a lone Alt, released with no other input, as the keystroke "alt".
    if bare && (key == "alt" || key == "f10") {
        let acted = bar.update(cx, |bar, cx| bar.toggle_keyboard(window, cx));
        if acted && key == "f10" {
            cx.stop_propagation();
        }
    } else if modifiers.alt && !(modifiers.control || modifiers.shift || modifiers.platform) {
        if bar.update(cx, |bar, cx| bar.open_mnemonic(key, window, cx)) {
            cx.stop_propagation();
        }
    }
}

/// A menu title split at its `&` marker: "&File" has the mnemonic F; "&&" and "& " stay ampersands.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Title {
    before: String,
    mnemonic: Option<String>,
    after: String,
}

impl Title {
    fn parse(name: &str) -> Self {
        let (mut before, mut mnemonic, mut after) = (String::new(), None, String::new());
        let mut chars = name.chars().peekable();
        while let Some(c) = chars.next() {
            let text = if mnemonic.is_none() {
                &mut before
            } else {
                &mut after
            };
            if c != '&' || chars.peek().is_none_or(|next| next.is_whitespace()) {
                text.push(c);
            } else if chars.peek() == Some(&'&') {
                chars.next();
                text.push('&');
            } else if mnemonic.is_none()
                && let Some(next) = chars.next()
            {
                mnemonic = Some(next.to_string());
            }
        }
        Self {
            before,
            mnemonic,
            after,
        }
    }

    /// The title without its marker: what is drawn and what a screen reader says.
    fn plain(&self) -> String {
        format!(
            "{}{}{}",
            self.before,
            self.mnemonic.as_deref().unwrap_or_default(),
            self.after
        )
    }

    fn is_opened_by(&self, key: &str) -> bool {
        self.mnemonic
            .as_deref()
            .is_some_and(|mnemonic| mnemonic.to_lowercase() == key.to_lowercase())
    }
}

/// The application menu bar, for Windows and Linux.
pub struct AppMenuBar {
    menus: Vec<Entity<AppMenu>>,
    /// The open menu.
    selected_index: Option<usize>,
    action_context: Option<FocusHandle>,
    accessibility_label: SharedString,
    scroll_handle: ScrollHandle,
    focus_handle: FocusHandle,
    /// The bar has the keyboard (Alt, F10 or a mnemonic); `cursor` is the title the keys act on.
    keyboard: bool,
    cursor: Option<usize>,
    /// Alt is down: the mnemonics show.
    alt_held: bool,
    /// The menus changed while one was open: they reload when it closes.
    reload_pending: bool,
    focus_out: Option<Subscription>,
}

impl AppMenuBar {
    /// Create a new app menu bar; once drawn, a lone Alt tap or F10 gives it the keyboard,
    /// and Alt with a title's `&` letter opens that menu (`"&File"`; `"&&"` is a literal `&`).
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let mut this = Self {
                selected_index: None,
                action_context: None,
                accessibility_label: "Menu bar".into(),
                menus: Vec::new(),
                scroll_handle: ScrollHandle::new(),
                focus_handle: cx.focus_handle(),
                keyboard: false,
                cursor: None,
                alt_held: false,
                reload_pending: false,
                focus_out: None,
            };
            this.reload(cx);
            this
        })
    }

    /// Reload the menus from the app; with a menu open or the keyboard on the bar, once it lets go.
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
        self.cursor = None;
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

    /// Tell the bar whether Alt is down, so the titles underline their mnemonics while it is.
    pub fn set_alt_held(&mut self, held: bool, cx: &mut Context<Self>) {
        if self.alt_held != held {
            self.alt_held = held;
            cx.notify();
        }
    }

    fn mnemonics_visible(&self) -> bool {
        self.alt_held || self.is_active()
    }

    /// Opens the menu whose title has `key` as its mnemonic; whether one did.
    fn open_mnemonic(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let found = self
            .menus
            .iter()
            .position(|menu| menu.read(cx).title.is_opened_by(key));
        let Some(ix) = found else {
            return false;
        };
        self.keyboard = true;
        self.set_selected_index(Some(ix), window, cx);
        true
    }

    /// Once the bar has the keyboard, the letter alone does what Alt with it does.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = &event.keystroke.modifiers;
        if self.keyboard
            && self.selected_index.is_none()
            && !(modifiers.control || modifiers.platform || modifiers.function)
            && self.open_mnemonic(&event.keystroke.key, window, cx)
        {
            cx.stop_propagation();
        }
    }

    fn on_move_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.selected_index.or(self.cursor) else {
            return;
        };

        let new_ix = if at == 0 {
            self.menus.len().saturating_sub(1)
        } else {
            at.saturating_sub(1)
        };
        self.move_to(new_ix, window, cx);
    }

    fn on_move_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.selected_index.or(self.cursor) else {
            return;
        };

        let new_ix = if at + 1 >= self.menus.len() {
            0
        } else {
            at + 1
        };
        self.move_to(new_ix, window, cx);
    }

    fn move_to(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_index.is_some() {
            self.set_selected_index(Some(ix), window, cx);
        } else {
            self.cursor = Some(ix);
            cx.notify();
        }
    }

    fn on_cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        self.set_selected_index(None, window, cx);
    }

    fn on_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let (None, Some(ix)) = (self.selected_index, self.cursor) {
            self.set_selected_index(Some(ix), window, cx);
        }
    }

    /// Whether it acted: a bar with no menus leaves the key to the app.
    fn toggle_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.menus.is_empty() {
            return false;
        }
        if self.is_active() {
            self.set_selected_index(None, window, cx);
            return true;
        }
        self.remember_focus(window, cx);
        self.keyboard = true;
        self.cursor = Some(0);
        self.focus_handle.focus(window, cx);
        cx.notify();
        true
    }

    /// Keeps the focus the bar interrupted, to give it back and to run the menu's actions there.
    fn remember_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.action_context.is_none() {
            self.action_context = window
                .focused(cx)
                .filter(|focus| focus != &self.focus_handle);
        }
    }

    /// A click elsewhere gives the keyboard back to the app.
    fn focus_left(&mut self, cx: &mut Context<Self>) {
        self.selected_index = None;
        self.action_context = None;
        self.keyboard = false;
        self.cursor = None;
        if self.reload_pending {
            self.reload(cx);
        }
        cx.notify();
    }

    fn set_selected_index(
        &mut self,
        ix: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ix.is_some() {
            self.remember_focus(window, cx);
            self.cursor = ix;
        } else {
            if let Some(action_context) = self.action_context.take() {
                action_context.focus(window, cx);
            } else if self.focus_handle.contains_focused(window, cx) {
                // Nothing to give the focus back to; kept, the bar's bindings would swallow keys.
                window.blur(cx);
            }
            self.keyboard = false;
            self.cursor = None;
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

    /// While the user is in the bar, its menus wait to reload.
    fn is_active(&self) -> bool {
        self.keyboard || self.selected_index.is_some()
    }
}

impl Render for AppMenuBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.focus_out.is_none() {
            let this = cx.entity().downgrade();
            self.focus_out = Some(
                window.on_focus_out(&self.focus_handle, cx, move |_, _, cx| {
                    _ = this.update(cx, |bar, cx| bar.focus_left(cx));
                }),
            );
        }
        let (window_id, entity) = (window.window_handle().window_id(), cx.entity().downgrade());
        cx.default_global::<MenuBars>().0.insert(window_id, entity);

        div()
            .relative()
            .size_full()
            .child(
                h_flex()
                    .id("app-menu-bar")
                    .role(Role::MenuBar)
                    .aria_label(self.accessibility_label.clone())
                    .key_context(CONTEXT)
                    .track_focus(&self.focus_handle)
                    .on_key_down(cx.listener(Self::on_key_down))
                    .on_action(cx.listener(Self::on_move_left))
                    .on_action(cx.listener(Self::on_move_right))
                    .on_action(cx.listener(Self::on_cancel))
                    .on_action(
                        cx.listener(|bar, _: &SelectDown, window, cx| bar.on_open(window, cx)),
                    )
                    .on_action(cx.listener(|bar, _: &SelectUp, window, cx| bar.on_open(window, cx)))
                    .on_action(cx.listener(|bar, _: &Confirm, window, cx| bar.on_open(window, cx)))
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
    title: Title,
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
        let title = Title::parse(&menu.name);
        cx.new(|_| Self {
            ix,
            menu_bar,
            title,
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
                let name = self.title.plain();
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
        let bar = self.menu_bar.read(cx);
        let on_cursor = bar.keyboard && bar.cursor == Some(self.ix);
        let underline = bar.mnemonics_visible();
        let title = &self.title;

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
                    // The bar keeps the focus; a screen reader reads the title the keys stand on.
                    .active_descendant(on_cursor && !is_open)
                    .accessibility_label(title.plain())
                    .child(
                        h_flex()
                            .child(title.before.clone())
                            .children(title.mnemonic.clone().map(|mnemonic| {
                                div()
                                    .when(underline, |this| this.underline())
                                    .child(mnemonic)
                            }))
                            .child(title.after.clone()),
                    )
                    .open(is_open || on_cursor)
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
                menu_bar: cx.new(|cx| AppMenuBar {
                    menus: Vec::new(),
                    selected_index: None,
                    action_context: None,
                    accessibility_label: "Menu bar".into(),
                    scroll_handle: ScrollHandle::new(),
                    focus_handle: cx.focus_handle(),
                    keyboard: false,
                    cursor: None,
                    alt_held: false,
                    reload_pending: false,
                    focus_out: None,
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

    #[gpui::test]
    fn a_lone_alt_or_f10_gives_the_bar_the_keyboard(cx: &mut TestAppContext) {
        let (bar, cx) = open_bar(&["File", "Edit"], cx);
        let keys = |cx: &mut gpui::VisualTestContext| {
            bar.read_with(cx, |bar, _| (bar.keyboard, bar.cursor))
        };

        // GPUI makes a keystroke of a lone modifier only in an active window.
        cx.update(|window, _| window.activate_window());
        redraw(cx);
        cx.simulate_modifiers_change(gpui::Modifiers::alt());
        cx.simulate_modifiers_change(gpui::Modifiers::none());
        redraw(cx);
        assert_eq!(
            keys(cx),
            (true, Some(0)),
            "a lone Alt takes the bar, on its first title"
        );

        cx.simulate_keystrokes("f10");
        redraw(cx);
        assert_eq!(keys(cx), (false, None), "a second key gives it back");
        cx.simulate_keystrokes("f10");
        redraw(cx);
        assert_eq!(keys(cx), (true, Some(0)), "F10 takes the bar too");
        cx.simulate_keystrokes("escape");
        redraw(cx);
        assert_eq!(keys(cx), (false, None));

        cx.simulate_modifiers_change(gpui::Modifiers::alt());
        cx.simulate_keystrokes("alt-x");
        cx.simulate_modifiers_change(gpui::Modifiers::none());
        redraw(cx);
        assert_eq!(
            keys(cx),
            (false, None),
            "Alt with another key leaves the bar alone"
        );

        let save = Title::parse("Save & Exit");
        assert_eq!((save.plain(), save.mnemonic), ("Save & Exit".into(), None));
    }
}
