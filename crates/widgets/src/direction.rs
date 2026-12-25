//! Which side the interface starts on: the left, and in Arabic the right.
//!
//! Views say `ps_2` (padding at the start) and `pe_2` (at the end) instead of `pl_2` and `pr_2`,
//! and lay out rows with [`h_flex`], so one view does for both. `left` and `right` are for what
//! doesn't turn around: code, the terminal, pictures and pages.

use gpui_kit::component::IconName;
use gpui_kit::{
    AbsoluteLength, AlignItems, DefiniteLength, Div, JustifyContent, Length, Styled, div, rems,
};

/// Whether the interface starts on the right.
#[must_use]
pub fn rtl() -> bool {
    i18n::current().is_rtl()
}

/// A row with its children centered on its height, the first one at the start.
#[must_use]
pub fn h_flex() -> Div {
    let row = div().flex().items_center();
    if rtl() {
        row.flex_row_reverse()
    } else {
        row.flex_row()
    }
}

/// `left` as it is, or `right` where the interface starts on the right.
pub fn sided<T>(left: T, right: T) -> T {
    if rtl() { right } else { left }
}

/// The arrow of what is closed and opens below, or of what leads on.
#[must_use]
pub fn chevron_on() -> IconName {
    sided(IconName::ChevronRight, IconName::ChevronLeft)
}

/// The arrow back.
#[must_use]
pub fn arrow_back() -> IconName {
    sided(IconName::ArrowLeft, IconName::ArrowRight)
}

/// The arrow on.
#[must_use]
pub fn arrow_on() -> IconName {
    sided(IconName::ArrowRight, IconName::ArrowLeft)
}

macro_rules! steps {
    ($($rems:literal $ps:ident $pe:ident;)*) => {
        $(
            #[must_use]
            fn $ps(self) -> Self {
                self.ps(rems($rems))
            }
            #[must_use]
            fn $pe(self) -> Self {
                self.pe(rems($rems))
            }
        )*
    };
}

/// Styles by start and end instead of left and right.
pub trait Sided: Styled {
    /// Padding at the start.
    #[must_use]
    fn ps(self, length: impl Into<DefiniteLength> + Clone) -> Self {
        if rtl() {
            self.pr(length)
        } else {
            self.pl(length)
        }
    }

    /// Padding at the end.
    #[must_use]
    fn pe(self, length: impl Into<DefiniteLength> + Clone) -> Self {
        if rtl() {
            self.pl(length)
        } else {
            self.pr(length)
        }
    }

    steps! {
        0.125 ps_0p5 pe_0p5;
        0.25 ps_1 pe_1;
        0.375 ps_1p5 pe_1p5;
        0.5 ps_2 pe_2;
        0.625 ps_2p5 pe_2p5;
        0.75 ps_3 pe_3;
        1. ps_4 pe_4;
        1.5 ps_6 pe_6;
        2.25 ps_9 pe_9;
    }

    /// Margin at the start.
    #[must_use]
    fn ms(self, length: impl Into<Length> + Clone) -> Self {
        if rtl() {
            self.mr(length)
        } else {
            self.ml(length)
        }
    }

    /// Margin at the end.
    #[must_use]
    fn me(self, length: impl Into<Length> + Clone) -> Self {
        if rtl() {
            self.ml(length)
        } else {
            self.mr(length)
        }
    }

    /// Placed this far from the start.
    #[must_use]
    fn inset_start(self, length: impl Into<Length> + Clone) -> Self {
        if rtl() {
            self.right(length)
        } else {
            self.left(length)
        }
    }

    /// Placed this far from the end.
    #[must_use]
    fn inset_end(self, length: impl Into<Length> + Clone) -> Self {
        if rtl() {
            self.left(length)
        } else {
            self.right(length)
        }
    }

    /// The width of the border at the start.
    #[must_use]
    fn border_s(mut self, width: impl Into<AbsoluteLength>) -> Self {
        let widths = &mut self.style().border_widths;
        *sided(&mut widths.left, &mut widths.right) = Some(width.into());
        self
    }

    /// The width of the border at the end.
    #[must_use]
    fn border_e(mut self, width: impl Into<AbsoluteLength>) -> Self {
        let widths = &mut self.style().border_widths;
        *sided(&mut widths.right, &mut widths.left) = Some(width.into());
        self
    }

    /// The corners at the start.
    #[must_use]
    fn rounded_s(self, radius: impl Into<AbsoluteLength> + Clone) -> Self {
        if rtl() {
            self.rounded_r(radius)
        } else {
            self.rounded_l(radius)
        }
    }

    /// The lower corner at the start.
    #[must_use]
    fn rounded_bs(self, radius: impl Into<AbsoluteLength> + Clone) -> Self {
        if rtl() {
            self.rounded_br(radius)
        } else {
            self.rounded_bl(radius)
        }
    }

    /// The children of an [`h_flex`] at its end.
    #[must_use]
    fn justify_to_end(mut self) -> Self {
        // Not `justify_end`, which is the right side also where a row starts there.
        self.style().justify_content = Some(JustifyContent::FlexEnd);
        self
    }

    /// The children of a column at its start.
    #[must_use]
    fn items_at_start(mut self) -> Self {
        self.style().align_items = Some(sided(AlignItems::Start, AlignItems::End));
        self
    }

    /// The children of a column at its end.
    #[must_use]
    fn items_at_end(mut self) -> Self {
        self.style().align_items = Some(sided(AlignItems::End, AlignItems::Start));
        self
    }

    /// Lines against the end.
    #[must_use]
    fn text_to_end(self) -> Self {
        if rtl() {
            self.text_left()
        } else {
            self.text_right()
        }
    }
}

impl<T: Styled> Sided for T {}
