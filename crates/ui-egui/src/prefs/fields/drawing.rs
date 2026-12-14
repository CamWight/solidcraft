//! Stored preferences on the Drawing page (`PAGE_DRAWING`, #32424).
//!
//! Each entry is one field of `Prefs`, in `preference_settings!`'s form:
//! `field: Type = default, PAGE[, accept(range)][ => control(...)];`. Add a new preference
//! to the file of the page whose Defaults resets it, in alphabetical order by field name, so
//! two new preferences rarely land on the same line.

macro_rules! drawing_preferences {
    ($next:ident $(, $rest:ident)* ; $($fields:tt)*) => {
        $next! { $($rest),* ; $($fields)*
            /// The template new drawings of an assembly start from: an assembly's built-in, by name (ISO A2
            /// when not set, or set to one this version doesn't have for an assembly), or a template
            /// file's path (#22120).
            assembly_drawing_template: String = template::default_for(true).into(), PAGE_DRAWING;
            /// First or third angle for new drawings (third when not set, or set to one this version
            /// doesn't know).
            default_projection: Projection = Projection::Third, PAGE_DRAWING;
            /// Scales true size on the drawing sheet so 100 % measures 1 mm as 1 mm on this screen, against
            /// a ruler held to the 100 mm bar in Preferences.
            drawing_calibration: f32 = 1.0, PAGE_DRAWING, accept(0.5..=2.0) => slider("ui.sheet_page.calibration", 0.5..=2.0, 0.005, |v| format!("{v:.3}×"), "prefs:drawing_calibration");
            /// Your colour for a drawing's centre lines, or `None` for the theme's (a theme file's
            /// `paper_lines`, else SolidCraft's red), on screen and in exports (#18991,
            /// `crate::drawing_sheet_page::line_colours`).
            drawing_centre_line_colour: Option<[u8; 3]> = None, PAGE_DRAWING;
            /// Your colour for a drawing's dimension, extension and leader lines, or `None` for the theme's.
            drawing_dimension_line_colour: Option<[u8; 3]> = None, PAGE_DRAWING;
            /// Your colour for the words of a drawing's dimensions and notes, or `None` for the theme's.
            drawing_dimension_text_colour: Option<[u8; 3]> = None, PAGE_DRAWING;
            /// Your colour for a drawing's hidden lines, or `None` for the theme's.
            drawing_hidden_line_colour: Option<[u8; 3]> = None, PAGE_DRAWING;
            /// The on-screen drawing canvas pattern: datum_cloud, grid or none (default none, a plain background).
            drawing_sheet_backdrop: String = "none".into(), PAGE_DRAWING;
            /// The drawing sheet's colour on screen: `auto` (follows the theme: White in a light theme, the
            /// theme's dark sheet in a dark one), `white`, `blueprint` or `prussian_blue`
            /// (`crate::drawing_sheet_page::SheetColour`). Screen only: printed
            /// and exported sheets are always white, and nothing reaches the design or undo.
            drawing_sheet_colour: String = "white".into(), PAGE_DRAWING;
            /// Where the Drawing workspace shows its sheet chooser.
            drawing_sheets_visibility: String = "multiple".into(), PAGE_DRAWING;
            /// The template new drawings of a part start from: a part's built-in, by name (ISO A3 when not set,
            /// or set to one this version doesn't have for a part), or a template file's path (#22120).
            part_drawing_template: String = template::default_for(false).into(), PAGE_DRAWING;
        }
    };
}
