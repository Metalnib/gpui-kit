use std::rc::Rc;
use std::sync::OnceLock;

use gpui_base::{LayoutDirection, LogicalStyledExt as _};

use crate::{
    ActiveTheme, Icon, IconName, InteractiveElementExt as _, Sizable as _, Size, StyledExt, h_flex,
};
#[cfg(target_os = "linux")]
use gpui::Subscription;
use gpui::{
    AnyElement, App, Background, ClickEvent, Context, Corners, Decorations, DefiniteLength, Hsla,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Render, RenderOnce, Rgba,
    Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, TitlebarOptions,
    Window, WindowButton, WindowButtonLayout, WindowControlArea, WindowOptions, div,
    linear_color_stop, linear_gradient, prelude::FluentBuilder as _, px, rems,
};
use gpui_base::TestSupportExt as _;
use rust_i18n::t;
use smallvec::SmallVec;

pub const TITLE_BAR_HEIGHT: Pixels = px(34.);

/// Windows 11's caption font first; Windows 10's Segoe MDL2 Assets shares its code points.
const CAPTION_FONTS: [&str; 2] = ["Segoe Fluent Icons", "Segoe MDL2 Assets"];
const GLYPH_MINIMIZE: char = '\u{E921}';
const GLYPH_MAXIMIZE: char = '\u{E922}';
const GLYPH_RESTORE: char = '\u{E923}';
const GLYPH_CLOSE: char = '\u{E8BB}';
/// The glyph side Windows 11 draws its caption buttons at.
const WINDOWS_GLYPH: Pixels = px(10.);
/// The hover red of the Windows 11 close button, in both light and dark.
const WINDOWS_CLOSE_RED: u32 = 0xC42B1C;

fn caption_font(cx: &App) -> &'static str {
    static FAMILY: OnceLock<&'static str> = OnceLock::new();
    FAMILY.get_or_init(|| {
        let text_system = cx.text_system();
        CAPTION_FONTS
            .into_iter()
            .find(|name| {
                let id = text_system.resolve_font(&gpui::font(*name));
                // A missing family resolves to a fallback, not recorded under its name.
                text_system
                    .get_font_for_id(id)
                    .is_some_and(|font| font.family.as_ref() == *name)
            })
            .unwrap_or(CAPTION_FONTS[1])
    })
}
#[cfg(target_os = "macos")]
const TITLE_BAR_LEFT_PADDING: Pixels = px(80.);
#[cfg(not(target_os = "macos"))]
const TITLE_BAR_LEFT_PADDING: Pixels = px(12.);

fn default_title_bar_background(title_bar: Hsla, background: Hsla) -> Background {
    let title_bar_rgb = title_bar.to_rgb();
    let background_rgb = background.to_rgb();
    let mixed = Hsla::from(Rgba {
        r: title_bar_rgb.r * 0.55 + background_rgb.r * 0.45,
        g: title_bar_rgb.g * 0.55 + background_rgb.g * 0.45,
        b: title_bar_rgb.b * 0.55 + background_rgb.b * 0.45,
        a: title_bar_rgb.a * 0.55 + background_rgb.a * 0.45,
    });

    linear_gradient(
        180.,
        linear_color_stop(mixed, 0.),
        linear_color_stop(title_bar, 1.),
    )
}

/// The pixel size of the window controls the title bar draws on Windows and Linux.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct CaptionButtons {
    /// Each control's width, default [`TITLE_BAR_HEIGHT`].
    pub width: Pixels,
    /// Each control's height, default [`TITLE_BAR_HEIGHT`].
    pub height: Pixels,
    /// The side of each control's glyph, default 14 px (10 px on Windows, which draws Segoe's).
    pub glyph: Pixels,
}

impl Default for CaptionButtons {
    fn default() -> Self {
        Self {
            width: TITLE_BAR_HEIGHT,
            height: TITLE_BAR_HEIGHT,
            glyph: if cfg!(target_os = "windows") {
                WINDOWS_GLYPH
            } else {
                px(14.)
            },
        }
    }
}

impl CaptionButtons {
    /// Set the width of each control.
    pub fn with_width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    /// Set the height of each control.
    pub fn with_height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }

    /// Set the side of the controls' glyphs.
    pub fn with_glyph(mut self, glyph: Pixels) -> Self {
        self.glyph = glyph;
        self
    }
}

/// The window controls' accessible names on Windows and Linux; the default is the kit's locale.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CaptionNames {
    /// The minimize button.
    pub minimize: SharedString,
    /// The maximize button.
    pub maximize: SharedString,
    /// The maximize button of a maximized window.
    pub restore: SharedString,
    /// The close button.
    pub close: SharedString,
}

impl Default for CaptionNames {
    fn default() -> Self {
        Self {
            minimize: t!("TitleBar.minimize").to_string().into(),
            maximize: t!("TitleBar.maximize").to_string().into(),
            restore: t!("TitleBar.restore").to_string().into(),
            close: t!("TitleBar.close").to_string().into(),
        }
    }
}

impl CaptionNames {
    /// Set the name of the minimize button.
    pub fn with_minimize(mut self, name: impl Into<SharedString>) -> Self {
        self.minimize = name.into();
        self
    }

    /// Set the name of the maximize button.
    pub fn with_maximize(mut self, name: impl Into<SharedString>) -> Self {
        self.maximize = name.into();
        self
    }

    /// Set the name of the maximize button of a maximized window.
    pub fn with_restore(mut self, name: impl Into<SharedString>) -> Self {
        self.restore = name.into();
        self
    }

    /// Set the name of the close button.
    pub fn with_close(mut self, name: impl Into<SharedString>) -> Self {
        self.close = name.into();
        self
    }
}

/// TitleBar used to customize the appearance of the title bar.
///
/// We can put some elements inside the title bar.
#[derive(IntoElement)]
pub struct TitleBar {
    style: StyleRefinement,
    children: SmallVec<[AnyElement; 1]>,
    on_close_window: Option<Rc<Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>>>,
    window_controls: bool,
    caption_buttons: Option<CaptionButtons>,
    caption_names: Option<CaptionNames>,
}

impl TitleBar {
    /// Create a new TitleBar.
    pub fn new() -> Self {
        Self {
            style: StyleRefinement::default(),
            children: SmallVec::new(),
            on_close_window: None,
            window_controls: true,
            caption_buttons: None,
            caption_names: None,
        }
    }

    /// Size the window controls in pixels, so they follow the app's sizing, not the text size.
    pub fn caption_buttons(mut self, buttons: CaptionButtons) -> Self {
        self.caption_buttons = Some(buttons);
        self
    }

    /// Name the window controls in the app's own words and languages, not the kit's locale.
    pub fn caption_names(mut self, names: CaptionNames) -> Self {
        self.caption_names = Some(names);
        self
    }

    /// Set whether the title bar draws the minimize, maximize and close buttons on
    /// Windows and Linux, default is `true`.
    ///
    /// Turn it off when the window puts its own window buttons among the title bar
    /// children. It does not touch macOS: the traffic lights belong to the system
    /// (hide them with `Window::set_native_titlebar_visibility`), and the start
    /// padding kept for them stays.
    pub fn window_controls(mut self, visible: bool) -> Self {
        self.window_controls = visible;
        self
    }

    /// Returns the default title bar options for compatible with the [`crate::TitleBar`].
    pub fn title_bar_options() -> TitlebarOptions {
        TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: Some(gpui::point(px(9.0), px(9.0))),
        }
    }

    /// Returns the default window options for compatible with the [`crate::TitleBar`].
    ///
    /// Use this as the base of the [`WindowOptions`] of any window that renders a
    /// [`crate::TitleBar`], so the title bar owns dragging and double clicking itself:
    ///
    /// ```no_run
    /// # mod gpui_kit { pub use gpui::*; pub extern crate gpui_component as component; }
    /// # use gpui_kit::WindowOptions;
    /// # use gpui_kit::component::TitleBar;
    /// let options = WindowOptions {
    ///     window_min_size: None,
    ///     ..TitleBar::window_options()
    /// };
    /// ```
    pub fn window_options() -> WindowOptions {
        WindowOptions {
            titlebar: Some(Self::title_bar_options()),
            // The title bar draws itself and moves the window via `start_window_move`,
            // so AppKit must not treat it as a system window-move region. Otherwise macOS
            // handles title bar double clicks on its own (in addition to `on_double_click`
            // below) and delays title bar clicks while disambiguating double clicks.
            app_owns_titlebar_drag: true,
            ..Default::default()
        }
    }

    /// Add custom for close window event, default is None, then click X button will call `window.remove_window()`.
    /// Linux and Windows only; on Windows it runs for mouse clicks and a screen reader's press.
    pub fn on_close_window(
        mut self,
        f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        if cfg!(any(target_os = "linux", target_os = "windows")) {
            self.on_close_window = Some(Rc::new(Box::new(f)));
        }
        self
    }
}

// On Windows a click reaches the button through the non-client hit test, so `on_click` acts on it there too.
#[derive(Clone)]
enum ControlIcon {
    Minimize,
    Restore,
    Maximize,
    Close {
        on_close_window: Option<Rc<Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>>>,
    },
}

fn window_button_layout(_cx: &App) -> WindowButtonLayout {
    #[cfg(target_os = "linux")]
    {
        _cx.button_layout()
            .unwrap_or_else(WindowButtonLayout::linux_default)
    }

    #[cfg(not(target_os = "linux"))]
    {
        WindowButtonLayout {
            left: [None; gpui::MAX_BUTTONS_PER_SIDE],
            right: [
                Some(WindowButton::Minimize),
                Some(WindowButton::Maximize),
                Some(WindowButton::Close),
            ],
        }
    }
}

fn supported_buttons(
    buttons: [Option<WindowButton>; gpui::MAX_BUTTONS_PER_SIDE],
    supported: gpui::WindowControls,
) -> SmallVec<[WindowButton; gpui::MAX_BUTTONS_PER_SIDE]> {
    buttons
        .into_iter()
        .flatten()
        .filter(|button| match button {
            WindowButton::Minimize => supported.minimize,
            WindowButton::Maximize => supported.maximize,
            WindowButton::Close => true,
        })
        .collect()
}

impl ControlIcon {
    fn minimize() -> Self {
        Self::Minimize
    }

    fn restore() -> Self {
        Self::Restore
    }

    fn maximize() -> Self {
        Self::Maximize
    }

    fn close(on_close_window: Option<Rc<Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>>>) -> Self {
        Self::Close { on_close_window }
    }

    fn id(&self) -> &'static str {
        match self {
            Self::Minimize => "minimize",
            Self::Restore => "restore",
            Self::Maximize => "maximize",
            Self::Close { .. } => "close",
        }
    }

    fn name_in(&self, names: &CaptionNames) -> SharedString {
        match self {
            Self::Minimize => names.minimize.clone(),
            Self::Restore => names.restore.clone(),
            Self::Maximize => names.maximize.clone(),
            Self::Close { .. } => names.close.clone(),
        }
    }

    /// The name assistive technology reads for the button, which has only an
    /// icon.
    fn label(&self) -> String {
        match self {
            Self::Minimize => t!("TitleBar.minimize"),
            Self::Restore => t!("TitleBar.restore"),
            Self::Maximize => t!("TitleBar.maximize"),
            Self::Close { .. } => t!("TitleBar.close"),
        }
        .to_string()
    }

    fn icon(&self) -> IconName {
        match self {
            Self::Minimize => IconName::WindowMinimize,
            Self::Restore => IconName::WindowRestore,
            Self::Maximize => IconName::WindowMaximize,
            Self::Close { .. } => IconName::WindowClose,
        }
    }

    fn glyph(&self) -> char {
        match self {
            Self::Minimize => GLYPH_MINIMIZE,
            Self::Restore => GLYPH_RESTORE,
            Self::Maximize => GLYPH_MAXIMIZE,
            Self::Close { .. } => GLYPH_CLOSE,
        }
    }

    fn window_control_area(&self) -> WindowControlArea {
        match self {
            Self::Minimize => WindowControlArea::Min,
            Self::Restore | Self::Maximize => WindowControlArea::Max,
            Self::Close { .. } => WindowControlArea::Close,
        }
    }

    fn is_close(&self) -> bool {
        matches!(self, Self::Close { .. })
    }

    #[inline]
    fn hover_fg(&self, cx: &App) -> Hsla {
        if self.is_close() && cfg!(target_os = "windows") {
            gpui::white()
        } else if self.is_close() {
            cx.theme().danger_foreground
        } else {
            cx.theme().secondary_foreground
        }
    }

    #[inline]
    fn hover_bg(&self, cx: &App) -> Hsla {
        if self.is_close() && cfg!(target_os = "windows") {
            gpui::rgb(WINDOWS_CLOSE_RED).into()
        } else if self.is_close() {
            cx.theme().danger
        } else {
            cx.theme().secondary_hover
        }
    }

    #[inline]
    fn active_bg(&self, cx: &mut App) -> Hsla {
        if self.is_close() && cfg!(target_os = "windows") {
            Hsla::from(gpui::rgb(WINDOWS_CLOSE_RED)).opacity(0.9)
        } else if self.is_close() {
            cx.theme().danger_active
        } else {
            cx.theme().secondary_active
        }
    }
}

/// One window control button.
#[derive(IntoElement)]
struct WindowControl {
    icon: ControlIcon,
    /// The share of a rounded window corner this button covers. GPUI clips
    /// children to a rectangle, so the title bar's rounding does not reach
    /// the hover and active backgrounds.
    corner_radii: Corners<Pixels>,
    size: Option<CaptionButtons>,
    names: Option<CaptionNames>,
}

impl RenderOnce for WindowControl {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let is_linux = cfg!(target_os = "linux");
        let is_windows = cfg!(target_os = "windows");
        let icon = self.icon;
        let hover_fg = icon.hover_fg(cx);
        let hover_bg = icon.hover_bg(cx);
        let active_bg = icon.active_bg(cx);
        let clicked = icon.clone();
        let on_close_window = match &icon {
            ControlIcon::Close { on_close_window } => on_close_window.clone(),
            _ => None,
        };
        let size = self.size;

        div()
            .id(icon.id())
            .test_support()
            .role(Role::Button)
            .aria_label(match &self.names {
                Some(names) => icon.name_in(names),
                None => icon.label().into(),
            })
            .flex()
            .w(size.map_or(TITLE_BAR_HEIGHT, |size| size.width))
            .map(|this| match size {
                Some(size) => this.h(size.height),
                None => this.h_full(),
            })
            .flex_shrink_0()
            .justify_center()
            .content_center()
            .items_center()
            .rounded_tl(self.corner_radii.top_left)
            .rounded_tr(self.corner_radii.top_right)
            .hover(|style| style.bg(hover_bg).text_color(hover_fg))
            .active(|style| style.bg(active_bg).text_color(hover_fg))
            .when(is_windows, |this| {
                this.window_control_area(icon.window_control_area())
                    // Windows acts on the button through the caption hit test.
                    // Mark the press as taken so the bar does not read it, plus
                    // any drift, as the start of a window move: that move
                    // releases the mouse capture the press holds, and the click
                    // is lost. Propagation is left alone so the native press
                    // still ends in the button's action.
                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                        window.prevent_default();
                    })
            })
            .when(is_linux, |this| {
                this.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
            })
            .when(is_linux || is_windows, |this| {
                this.on_click(move |_, window, cx| {
                    // Without a handler, Windows closes through WM_CLOSE and the should-close hook.
                    if is_windows
                        && on_close_window.is_none()
                        && matches!(clicked, ControlIcon::Close { .. })
                    {
                        return;
                    }
                    // Else the platform would act on a Windows click a second time.
                    cx.stop_propagation();
                    match clicked {
                        ControlIcon::Minimize => window.minimize_window(),
                        ControlIcon::Restore | ControlIcon::Maximize => window.zoom_window(),
                        ControlIcon::Close { .. } => {
                            if let Some(f) = on_close_window.clone() {
                                f(&ClickEvent::default(), window, cx);
                            } else {
                                window.remove_window();
                            }
                        }
                    }
                })
            })
            .map(|this| {
                if is_windows {
                    let glyph = size.map_or(WINDOWS_GLYPH, |size| size.glyph);
                    this.child(
                        div()
                            .font_family(caption_font(cx))
                            .text_size(glyph)
                            .line_height(glyph)
                            .child(icon.glyph().to_string()),
                    )
                } else {
                    this.child(match size {
                        Some(size) => Icon::new(icon.icon()).with_size(Size::Size(size.glyph)),
                        None => Icon::new(icon.icon()).small(),
                    })
                }
            })
    }
}

/// The corner radii of the button at `ix` of `count` in a group whose outer
/// corners are `corner_radii`: only the outermost buttons meet the window's
/// corner.
fn control_corner_radii(
    ix: usize,
    count: usize,
    corner_radii: Corners<Pixels>,
    rtl: bool,
) -> Corners<Pixels> {
    // The group is a `flex_row_dir` row, laid out from the right in RTL.
    let (leftmost, rightmost) = if rtl { (count - 1, 0) } else { (0, count - 1) };
    Corners {
        top_left: if ix == leftmost {
            corner_radii.top_left
        } else {
            px(0.)
        },
        top_right: if ix == rightmost {
            corner_radii.top_right
        } else {
            px(0.)
        },
        ..Default::default()
    }
}

#[derive(IntoElement)]
struct WindowControls {
    id: &'static str,
    buttons: [Option<WindowButton>; gpui::MAX_BUTTONS_PER_SIDE],
    /// The window corner this group sits in: its top-left radius at the left
    /// edge of the title bar, its top-right radius at the right edge.
    corner_radii: Corners<Pixels>,
    on_close_window: Option<Rc<Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>>>,
    size: Option<CaptionButtons>,
    names: Option<CaptionNames>,
}

impl RenderOnce for WindowControls {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if cfg!(target_os = "macos") || cfg!(target_family = "wasm") {
            return div().id(self.id).test_support();
        }

        // Under server-side decorations the window manager already renders
        // its own title bar, complete with min/max/close; drawing ours as
        // well stacks a duplicate set of controls on top of it (most
        // visibly two close buttons). gpui falls back to server-side
        // decorations on X11 sessions without a compositor, and a Wayland
        // compositor may grant server mode even when client mode was
        // requested. Skip ours unless this window is actually client-side
        // decorated, mirroring the `is_client_decorated` gating of the
        // title bar's window-menu overlay.
        #[cfg(target_os = "linux")]
        if !matches!(window.window_decorations(), Decorations::Client { .. }) {
            return div().id(self.id).test_support();
        }

        // The window manager declares which controls it can honor; a tiling
        // compositor may support neither minimize nor maximize.
        let buttons = supported_buttons(self.buttons, window.window_controls());
        let count = buttons.len();
        let rtl = LayoutDirection::global(cx).is_rtl();

        // In RTL the controls sit on the start (left) edge, close outermost.
        h_flex()
            .flex_row_dir(cx)
            .id(self.id)
            .test_support()
            .items_center()
            .flex_shrink_0()
            .h_full()
            .children(
                buttons
                    .into_iter()
                    .enumerate()
                    .map(|(ix, button)| WindowControl {
                        icon: match button {
                            WindowButton::Minimize => ControlIcon::minimize(),
                            WindowButton::Maximize if window.is_maximized() => {
                                ControlIcon::restore()
                            }
                            WindowButton::Maximize => ControlIcon::maximize(),
                            WindowButton::Close => ControlIcon::close(self.on_close_window.clone()),
                        },
                        corner_radii: control_corner_radii(ix, count, self.corner_radii, rtl),
                        size: self.size,
                        names: self.names.clone(),
                    }),
            )
    }
}

impl Styled for TitleBar {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for TitleBar {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

struct TitleBarState {
    should_move: bool,
    #[cfg(target_os = "linux")]
    // Keep the title bar in sync with system button-layout changes.
    _button_layout_subscription: Subscription,
}

// TODO: Remove this when GPUI has released v0.2.3
impl Render for TitleBarState {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl RenderOnce for TitleBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let is_client_decorated = matches!(window.window_decorations(), Decorations::Client { .. });
        let is_web = cfg!(target_family = "wasm");
        let is_linux = cfg!(target_os = "linux");
        let is_macos = cfg!(target_os = "macos");

        let state = window.use_state(cx, |_window, _state_cx| TitleBarState {
            should_move: false,
            #[cfg(target_os = "linux")]
            _button_layout_subscription: _state_cx
                .observe_button_layout_changed(_window, |_, _, cx| cx.notify()),
        });
        let radii = crate::window_corner_radii(window, cx);
        let button_layout = window_button_layout(cx);
        // The start controls (Linux only) sit after the bar's left padding,
        // so they round concentrically with the window corner. An absolute
        // padding the application sets moves them with it.
        let start_inset = match self.style.padding.left {
            Some(DefiniteLength::Absolute(length)) => length.to_pixels(window.rem_size()),
            _ => TITLE_BAR_LEFT_PADDING,
        };
        let start_corner = Corners {
            top_left: (radii.top_left - start_inset).max(px(0.)),
            ..Default::default()
        };
        // The end controls are flush with the end edge, which Linux keeps on
        // the right whatever the direction.
        let is_rtl = LayoutDirection::global(cx).is_rtl();
        // Fullscreen adds a start inset. Linux keeps it on the bar, after its
        // start controls; elsewhere it joins the outer padding, so a padding the
        // application sets covers it too.
        let fullscreen_inset = if window.is_fullscreen() && !is_linux {
            rems(0.75).to_pixels(window.rem_size())
        } else {
            px(0.)
        };
        let end_corner = if is_linux || !is_rtl {
            Corners {
                top_right: radii.top_right,
                ..Default::default()
            }
        } else {
            Corners {
                top_left: radii.top_left,
                ..Default::default()
            }
        };

        div().flex_shrink_0().child(
            div()
                .id("title-bar")
                .flex_row_dir(cx)
                .when(is_linux, |this| this.flex_row())
                .items_center()
                .justify_between()
                .h(TITLE_BAR_HEIGHT)
                // macOS draws its traffic lights on the left whatever the
                // direction; elsewhere the padding is on the start edge.
                .map(|this| {
                    if is_linux {
                        this.pl(TITLE_BAR_LEFT_PADDING)
                    } else if is_macos && is_rtl {
                        this.pl(TITLE_BAR_LEFT_PADDING).pr(fullscreen_inset)
                    } else if is_macos {
                        this.pl(TITLE_BAR_LEFT_PADDING + fullscreen_inset)
                    } else {
                        this.ps(TITLE_BAR_LEFT_PADDING + fullscreen_inset, cx)
                    }
                })
                .rounded_tl(radii.top_left)
                .rounded_tr(radii.top_right)
                .border_b_1()
                .border_color(cx.theme().title_bar_border)
                .bg(default_title_bar_background(
                    cx.theme().title_bar,
                    cx.theme().background,
                ))
                // The window controls inherit this, so a `text_color` given to
                // the bar reaches their icons too.
                .text_color(cx.theme().foreground)
                .refine_style(&self.style)
                .when(is_linux, |this| {
                    this.on_double_click(|_, window, _| window.zoom_window())
                })
                .when(is_macos, |this| {
                    this.on_double_click(|_, window, _| window.titlebar_double_click())
                })
                // After `on_double_click`, which is implemented for `Stateful` only.
                .test_support()
                .on_mouse_down_out(window.listener_for(&state, |state, _, _, _| {
                    state.should_move = false;
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    // A control that took the press, such as a Button or a
                    // focusable Select, prevents the default; its click must
                    // not turn into a window move on the smallest motion.
                    window.listener_for(&state, |state, _, window, cx| {
                        state.should_move = !window.default_prevented();
                        // The bar moves the window; it never starts a text
                        // selection. On Windows the press arrives through the
                        // caption hit test and the move loop swallows the
                        // release, so a started selection would follow the
                        // pointer afterwards.
                        crate::GlobalState::suppress_text_selection(cx);
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    window.listener_for(&state, |state, _, _, _| {
                        state.should_move = false;
                    }),
                )
                .on_mouse_move(window.listener_for(
                    &state,
                    |state, event: &gpui::MouseMoveEvent, window, cx| {
                        if event.pressed_button != Some(MouseButton::Left) {
                            state.should_move = false;
                            return;
                        }
                        if state.should_move {
                            state.should_move = false;
                            gpui_base::TextSelection::end(window, cx);
                            cx.stop_active_drag(window);
                            window.start_window_move();
                        }
                    },
                ))
                .when(is_linux && self.window_controls, |this| {
                    this.child(WindowControls {
                        id: "window-controls-start",
                        buttons: button_layout.left,
                        corner_radii: start_corner,
                        on_close_window: self.on_close_window.clone(),
                        size: self.caption_buttons,
                        names: self.caption_names.clone(),
                    })
                })
                .child(
                    h_flex()
                        .id("bar")
                        .h_full()
                        .justify_between()
                        .flex_shrink_0()
                        .flex_1()
                        // Without it the bar is never narrower than its content,
                        // and wide content pushes the window controls off the window.
                        .min_w_0()
                        .when(!is_web, |this| {
                            this.window_control_area(WindowControlArea::Drag)
                                .when(is_linux && window.is_fullscreen(), |this| {
                                    // Linux lays the bar out physically, so the
                                    // inset stays on the left in right-to-left.
                                    this.pl(rems(0.75))
                                })
                                .when(is_linux && is_client_decorated, |this| {
                                    this.child(
                                        div()
                                            .top_0()
                                            .left_0()
                                            .absolute()
                                            .size_full()
                                            .h_full()
                                            .on_mouse_down(
                                                MouseButton::Right,
                                                move |ev, window, _| {
                                                    window.show_window_menu(ev.position)
                                                },
                                            ),
                                    )
                                })
                        })
                        .children(self.children),
                )
                .when(self.window_controls, |this| {
                    this.child(WindowControls {
                        id: "window-controls",
                        buttons: button_layout.right,
                        corner_radii: end_corner,
                        on_close_window: self.on_close_window,
                        size: self.caption_buttons,
                        names: self.caption_names,
                    })
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{
        AppContext as _, Modifiers, Rgba, TestAppContext, VisualTestContext, linear_color_stop,
        linear_gradient, point, px,
    };
    use std::cell::Cell;

    use crate::button::Button;

    #[test]
    fn linux_window_controls_follow_layout_order_and_capabilities() {
        let layout = WindowButtonLayout {
            left: [
                Some(WindowButton::Close),
                Some(WindowButton::Minimize),
                None,
            ],
            right: [
                Some(WindowButton::Maximize),
                Some(WindowButton::Close),
                None,
            ],
        };
        let supported = gpui::WindowControls {
            fullscreen: true,
            maximize: false,
            minimize: true,
            window_menu: true,
        };

        assert_eq!(
            supported_buttons(layout.left, supported).as_slice(),
            [WindowButton::Close, WindowButton::Minimize]
        );
        assert_eq!(
            supported_buttons(layout.right, supported).as_slice(),
            [WindowButton::Close]
        );
    }

    const BUTTON: &str = "title-bar-button";

    struct BarWithButton {
        clicks: Rc<Cell<usize>>,
    }

    impl Render for BarWithButton {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let clicks = self.clicks.clone();
            TitleBar::new().child(div().w(px(200.)).child("App")).child(
                Button::new("open")
                    .label("Open")
                    .debug_selector(|| BUTTON.to_string())
                    .on_click(move |_, _, _| clicks.set(clicks.get() + 1)),
            )
        }
    }

    fn open(cx: &mut TestAppContext) -> (VisualTestContext, Rc<Cell<usize>>) {
        cx.update(crate::init);
        let clicks = Rc::new(Cell::new(0));
        let view = cx.new(|_| BarWithButton {
            clicks: clicks.clone(),
        });
        let window = cx.update(|cx| {
            cx.open_window(Default::default(), {
                let view = view.clone();
                move |window, cx| cx.new(|cx| crate::Root::new(view.clone(), window, cx))
            })
        });
        let window = cx.foreground_executor().block_test(window).unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        (cx, clicks)
    }

    /// Press, move one pixel, release, as a hand often does.
    fn click_with_drift(cx: &mut VisualTestContext, at: gpui::Point<Pixels>) {
        let drift = point(at.x + px(1.), at.y);
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(drift, Some(MouseButton::Left), Modifiers::default());
        cx.simulate_mouse_up(drift, MouseButton::Left, Modifiers::default());
    }

    #[gpui::test]
    fn a_press_on_a_control_keeps_its_click(cx: &mut TestAppContext) {
        let (mut cx, clicks) = open(cx);
        let at = cx
            .debug_bounds(BUTTON)
            .expect("the button is drawn")
            .center();
        click_with_drift(&mut cx, at);
        assert_eq!(clicks.get(), 1);
    }

    #[gpui::test]
    fn a_press_on_the_bar_does_not_start_a_text_selection(cx: &mut TestAppContext) {
        let (mut cx, _) = open(cx);
        let button = cx.debug_bounds(BUTTON).expect("the button is drawn");
        let bar = point(button.left() - px(100.), button.center().y);
        cx.simulate_mouse_down(bar, MouseButton::Left, Modifiers::default());
        cx.update(|_, cx| assert!(crate::GlobalState::is_text_selection_suppressed(cx)));
    }

    /// The test platform's `start_window_move` is `unimplemented!()`, so a
    /// press on the bar itself still reaching it shows up as this panic.
    #[gpui::test]
    #[should_panic(expected = "not implemented")]
    fn a_press_on_the_bar_itself_still_moves_the_window(cx: &mut TestAppContext) {
        let (mut cx, _) = open(cx);
        let button = cx.debug_bounds(BUTTON).expect("the button is drawn");
        click_with_drift(&mut cx, point(button.left() - px(100.), button.center().y));
    }

    const CONTENT: &str = "title-bar-content";

    const WIDE_CONTENT_END: &str = "title-bar-wide-content-end";

    struct WideBar;

    impl Render for WideBar {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            TitleBar::new().child(
                div()
                    .flex()
                    .w_full()
                    .min_w_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().w(px(5000.)).child("Tabs")),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(10.))
                            .debug_selector(|| WIDE_CONTENT_END.to_string()),
                    ),
            )
        }
    }

    #[gpui::test]
    fn wide_content_stays_inside_the_window(cx: &mut TestAppContext) {
        cx.update(crate::init);
        let view = cx.new(|_| WideBar);
        let window = cx.update(|cx| {
            cx.open_window(Default::default(), {
                let view = view.clone();
                move |window, cx| cx.new(|cx| crate::Root::new(view.clone(), window, cx))
            })
        });
        let window = cx.foreground_executor().block_test(window).unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let end = cx.debug_bounds(WIDE_CONTENT_END).expect("the end is drawn");
        let width = cx.update(|window, _| window.viewport_size().width);
        assert!(end.right() <= width, "{:?} > {:?}", end.right(), width);
    }

    struct Bar {
        window_controls: bool,
        start_padding: Option<Pixels>,
    }

    impl Render for Bar {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            TitleBar::new()
                .window_controls(self.window_controls)
                .when_some(self.start_padding, |this, padding| this.pl(padding))
                .child(
                    div()
                        .w(px(100.))
                        .debug_selector(|| CONTENT.to_string())
                        .child("App"),
                )
        }
    }

    fn open_bar(
        window_controls: bool,
        start_padding: Option<Pixels>,
        cx: &mut TestAppContext,
    ) -> VisualTestContext {
        cx.update(crate::init);
        let view = cx.new(|_| Bar {
            window_controls,
            start_padding,
        });
        let window = cx.update(|cx| {
            cx.open_window(Default::default(), {
                let view = view.clone();
                move |window, cx| cx.new(|cx| crate::Root::new(view.clone(), window, cx))
            })
        });
        let window = cx.foreground_executor().block_test(window).unwrap();
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx
    }

    #[cfg(feature = "test-support")]
    fn has_window_controls(cx: &mut VisualTestContext) -> bool {
        use gpui::ElementId;

        cx.update(|window, _| {
            gpui_base::test_support::find(window, &[], &ElementId::from("window-controls"))
                .is_some()
        })
    }

    fn content_start(cx: &mut VisualTestContext) -> Pixels {
        cx.debug_bounds(CONTENT)
            .expect("the content is drawn")
            .left()
    }

    fn enter_fullscreen(cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            window.toggle_fullscreen();
            // A real platform reports the resize that comes with fullscreen,
            // which redraws every view; the test window does not.
            window.refresh();
            window.draw(cx).clear(cx);
        });
    }

    #[cfg(feature = "test-support")]
    #[gpui::test]
    fn window_controls_can_be_turned_off(cx: &mut TestAppContext) {
        let mut shown = open_bar(true, None, cx);
        assert!(has_window_controls(&mut shown));
        let mut hidden = open_bar(false, None, cx);
        assert!(!has_window_controls(&mut hidden));
    }

    #[cfg(feature = "test-support")]
    #[cfg(not(any(target_os = "macos", target_family = "wasm")))]
    #[gpui::test]
    fn window_controls_are_named_buttons(cx: &mut TestAppContext) {
        use gpui::{ElementId, Role};

        let mut cx = open_bar(true, None, cx);
        // The bar draws its own controls only for client-side decorations;
        // the test window reports server-side ones by default.
        #[cfg(target_os = "linux")]
        {
            let window_handle = cx.update(|window, _| window.window_handle());
            cx.simulate_window_decorations_change(
                window_handle,
                Decorations::Client {
                    tiling: gpui::Tiling::default(),
                },
            );
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
        }
        cx.update(|window, _| {
            let controls = [
                ("minimize", "Minimize"),
                ("maximize", "Maximize"),
                ("restore", "Restore"),
                ("close", "Close"),
            ]
            .into_iter()
            .filter_map(|(id, name)| {
                gpui_base::test_support::find(window, &[], &ElementId::from(id))
                    .map(|control| (id, name, control))
            })
            .collect::<Vec<_>>();
            assert!(
                controls.iter().any(|(id, _, _)| *id == "close"),
                "the close button is drawn"
            );
            for (id, name, control) in controls {
                assert_eq!(control.role(), Some(Role::Button), "{id}");
                assert_eq!(control.label(), Some(name), "{id}");
            }
        });

        // The test platform cannot zoom a window, so the drawn Restore control is out of reach.
        let names = CaptionNames::default()
            .with_maximize("Grow")
            .with_restore("Shrink");
        assert_eq!(ControlIcon::Restore.name_in(&names), "Shrink");
    }

    /// On Windows the controls act through the native caption hit test. A
    /// press on one that drifts by a pixel must stay the control's, not turn
    /// into a window move (the test platform panics in `start_window_move`).
    #[cfg(feature = "test-support")]
    #[cfg(target_os = "windows")]
    #[gpui::test]
    fn a_press_on_a_window_control_does_not_move_the_window(cx: &mut TestAppContext) {
        use gpui::ElementId;

        let mut cx = open_bar(true, None, cx);
        let close = cx.update(|window, _| {
            gpui_base::test_support::find(window, &[], &ElementId::from("close"))
                .expect("the close button is drawn")
                .bounds()
        });
        click_with_drift(&mut cx, close.center());
    }

    #[gpui::test]
    fn fullscreen_adds_an_inset_to_the_default_padding(cx: &mut TestAppContext) {
        let mut cx = open_bar(true, None, cx);
        assert_eq!(content_start(&mut cx), TITLE_BAR_LEFT_PADDING);
        enter_fullscreen(&mut cx);
        let inset = cx.update(|window, _| rems(0.75).to_pixels(window.rem_size()));
        assert_eq!(content_start(&mut cx), TITLE_BAR_LEFT_PADDING + inset);
    }

    /// Linux lays the title bar out physically: the start controls stay on the
    /// left in right-to-left too, so the fullscreen inset belongs on that side.
    #[cfg(target_os = "linux")]
    #[gpui::test]
    fn fullscreen_adds_the_inset_after_the_start_controls_in_rtl(cx: &mut TestAppContext) {
        cx.update(|cx| LayoutDirection::Rtl.set_global(cx));
        let mut cx = open_bar(true, None, cx);
        assert_eq!(content_start(&mut cx), TITLE_BAR_LEFT_PADDING);
        enter_fullscreen(&mut cx);
        let inset = cx.update(|window, _| rems(0.75).to_pixels(window.rem_size()));
        assert_eq!(content_start(&mut cx), TITLE_BAR_LEFT_PADDING + inset);
    }

    /// Linux keeps the fullscreen inset on the drag area, after its start controls.
    #[cfg(not(target_os = "linux"))]
    #[gpui::test]
    fn a_set_padding_covers_the_fullscreen_inset(cx: &mut TestAppContext) {
        let mut cx = open_bar(false, Some(px(8.)), cx);
        assert_eq!(content_start(&mut cx), px(8.));
        enter_fullscreen(&mut cx);
        assert_eq!(content_start(&mut cx), px(8.));
    }

    #[test]
    fn test_title_bar_builder() {
        assert!(TitleBar::new().window_controls);
        assert!(!TitleBar::new().window_controls(false).window_controls);
    }

    #[test]
    fn test_default_title_bar_background() {
        let title_bar = Hsla::black();
        let background = Hsla::white();

        assert_eq!(
            default_title_bar_background(title_bar, background),
            linear_gradient(
                180.,
                linear_color_stop(
                    Hsla::from(Rgba {
                        r: 0.45,
                        g: 0.45,
                        b: 0.45,
                        a: 1.,
                    }),
                    0.,
                ),
                linear_color_stop(title_bar, 1.),
            )
        );
    }
}
