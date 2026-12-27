//! The fixed values of Kept's look, in one place: Microsoft's Fluent 2 for room, corners and text, and for motion
//! the rule that what is seen all day long does not move. New drawing takes its numbers from here.

/// Room between things. No other gaps: 2, 6 and 10 are there to line icons up.
pub mod gap {
    pub const HAIR: f32 = 2.;
    pub const TINY: f32 = 4.;
    pub const ICON: f32 = 6.;
    pub const SMALL: f32 = 8.;
    pub const SNUG: f32 = 10.;
    pub const NORMAL: f32 = 12.;
    pub const ROOMY: f32 = 16.;
    pub const WIDE: f32 = 20.;
    pub const LARGE: f32 = 24.;
    pub const HUGE: f32 = 32.;
}

/// Corners. None at the edge of the window or between parts that are joined.
pub mod corner {
    /// Things lower than 32: marks, small chips.
    pub const SMALL: f32 = 2.;
    /// Buttons, rows, fields.
    pub const CONTROL: f32 = 4.;
    /// Cards and the panel the files lie on.
    pub const CARD: f32 = 8.;
    /// Sheets and windows over the files.
    pub const SHEET: f32 = 12.;
}

/// Text sizes; the line is 16, 20, 22 and 26 high. Regular and semibold only.
pub mod text {
    pub const SMALL: f32 = 12.;
    pub const BODY: f32 = 14.;
    pub const SECTION: f32 = 16.;
    pub const TITLE: f32 = 20.;
}

/// Motion, in seconds. Going through files, opening folders and whatever a key does: none at all.
pub mod motion {
    /// What the mouse is over takes its colour; no movement.
    pub const HOVER: f32 = 0.1;
    /// A little slower when the mouse has left.
    pub const HOVER_OUT: f32 = 0.13;
    /// A small thing that appears.
    pub const SMALL: f32 = 0.15;
    /// A panel that arrives: the preview pane, the settings.
    pub const PANEL: f32 = 0.2;
    /// The same panel leaving, quicker than it came.
    pub const PANEL_OUT: f32 = 0.13;
    /// How far a held button gives way.
    pub const PRESSED: f32 = 0.97;
}

/// Windows' own "Animation effects" switch. Off: colours still fade, nothing moves.
pub fn animations() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
    let mut on = windows::core::BOOL(1);
    unsafe { _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), Default::default()) }
    on.as_bool()
}
