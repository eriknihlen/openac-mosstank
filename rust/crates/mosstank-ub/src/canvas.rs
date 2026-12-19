//! What a UB tool that draws on a canvas reaches the client's interface
//! through (`IUiRegistry`, `IPluginCanvas`, `IPluginPainter`): the canvas
//! and the images ([`MapUi`]) and the paint ([`MapPainter`]). The plugin
//! answers them with the SDK's canvas and painter; the dungeon map and the
//! clients readout draw through them.

use ac_plugin_abi::ui::Color;

/// A pointer press (`PointerEvent::kind`).
pub const POINTER_DOWN: u8 = 0;
/// A release.
pub const POINTER_UP: u8 = 1;
/// A move.
pub const POINTER_MOVE: u8 = 2;
/// A wheel notch.
pub const POINTER_WHEEL: u8 = 3;
/// A press the host cancelled.
pub const POINTER_CANCELLED: u8 = 4;
/// The pointer over the canvas with no button held (plugin API 1.6).
pub const POINTER_HOVER: u8 = ac_plugin_abi::ui::PointerEvent::HOVER;
/// The pointer no longer over the canvas after a hover (plugin API 1.6).
pub const POINTER_LEAVE: u8 = ac_plugin_abi::ui::PointerEvent::LEAVE;
/// The left button (`PointerEvent::button`).
pub const BUTTON_LEFT: u8 = 1;
/// Shift held (`PointerEvent::modifiers`).
pub const MODIFIER_SHIFT: u8 = 1;

/// An image the client holds for the plugin (handle 0: none).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MapImage {
    /// The client's number for it.
    pub handle: u32,
    /// Width, pixels.
    pub width: u32,
    /// Height, pixels.
    pub height: u32,
}

impl MapImage {
    /// The client issued it.
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.handle != 0
    }
}

/// A colour from its parts.
#[must_use]
pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color { r, g, b, a }
}

/// A drag's distance as whole pixels, halves away from zero, the way a
/// window position is kept.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn whole_pixels(value: f64) -> i32 {
    value
        .round()
        .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

/// How far from the screen's top-left corner a dragged canvas may stand: a
/// plugin cannot learn the screen's size.
pub const MAX_PLACE: i32 = 16_384;

/// A place never past the screen's top or left edge, nor farther off than
/// [`MAX_PLACE`].
#[must_use]
pub fn kept_place(x: i32, y: i32) -> (i32, i32) {
    (x.clamp(0, MAX_PLACE), y.clamp(0, MAX_PLACE))
}

/// Where a canvas standing at `place` goes so the point `grab` a press took
/// hold of is under the pointer at `at` (canvas pixels from where the
/// canvas was last put).
#[must_use]
pub fn dragged_place(place: (i32, i32), grab: (f64, f64), at: (f64, f64)) -> (i32, i32) {
    kept_place(
        place.0.saturating_add(whole_pixels(at.0 - grab.0)),
        place.1.saturating_add(whole_pixels(at.1 - grab.1)),
    )
}

/// What the map's canvas is registered with (`PluginCanvasDescriptor`).
#[derive(Debug, Clone, PartialEq)]
pub struct MapCanvasSpec {
    /// Its id.
    pub canvas_id: String,
    /// Width, pixels.
    pub width: i32,
    /// Height, pixels.
    pub height: i32,
    /// Pixels from the screen's top-left.
    pub offset: (f64, f64),
    /// Shown at once.
    pub start_visible: bool,
    /// Takes pointer input.
    pub accepts_pointer_input: bool,
}

/// The canvas and the images, as the client keeps them.
pub trait MapUi {
    /// Registers a canvas; its handle, `None` when refused.
    fn register_canvas(&mut self, spec: &MapCanvasSpec) -> Option<u32>;
    /// Shows or hides it.
    fn set_canvas_visible(&mut self, canvas: u32, visible: bool);
    /// Moves it: pixels from the screen's top-left (`IPluginCanvas.Offset`).
    fn set_canvas_offset(&mut self, canvas: u32, offset: (f64, f64));
    /// Asks for a repaint: [`DungeonMapController::paint`] on the next
    /// frame.
    fn invalidate_canvas(&mut self, canvas: u32);
    /// Removes it.
    fn remove_canvas(&mut self, canvas: u32);
    /// An object's icon, or no image.
    fn object_icon(&mut self, object_id: u32) -> MapImage;
    /// A piece of the client's own art (a surface id), or no image
    /// (`IPluginImages.FromClientArt`).
    fn client_art(&mut self, surface_id: u32) -> MapImage;
    /// Lets go of an image.
    fn release_image(&mut self, image: MapImage);
    /// How big a line of text is in the interface font, width and height;
    /// `None` from a view that cannot ask the client now.
    fn measure_text(&mut self, _text: &str) -> Option<(f64, f64)> {
        None
    }
}

/// What the paint draws with (`IPluginPainter`): pixels from the canvas's
/// top-left, y down.
pub trait MapPainter {
    /// The canvas's width.
    fn width(&self) -> i32;
    /// The canvas's height.
    fn height(&self) -> i32;
    /// Fills the canvas.
    fn clear(&mut self, color: &Color);
    /// Fills a rectangle (x, y, width, height).
    fn fill_rect(&mut self, rect: (f64, f64, f64, f64), color: &Color);
    /// Outlines a rectangle, inside its edges.
    fn stroke_rect(&mut self, rect: (f64, f64, f64, f64), color: &Color, thickness: f32);
    /// A straight line.
    fn draw_line(&mut self, from: (f64, f64), to: (f64, f64), color: &Color, thickness: f32);
    /// One line of text with its top-left at `at`.
    fn draw_text(&mut self, text: &str, at: (f64, f64), color: &Color, outline: bool);
    /// How big a line of text is: width and height.
    fn measure_text(&mut self, text: &str) -> (f64, f64);
    /// An image stretched over a rectangle (x, y, width, height), tinted.
    fn draw_image(&mut self, image: MapImage, rect: (f64, f64, f64, f64), tint: &Color);
    /// Clips what follows to a rectangle.
    fn push_clip(&mut self, rect: (f64, f64, f64, f64));
    /// Undoes the last clip.
    fn pop_clip(&mut self);
}
