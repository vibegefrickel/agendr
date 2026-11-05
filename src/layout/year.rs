//! The Year level: twelve small months. Phase 2 lays out the day cells.

use crate::{
    app::App,
    hit_test::{CalendarHitGeometry, YearHitGeometry},
};
use ratatui::layout::Rect;

/// Gives the day cells of the Year level for the mouse. The placeholder draws no cells yet, so
/// the list is empty.
#[expect(
    clippy::unnecessary_wraps,
    reason = "the year grid of phase 2 gives no geometry when it does not fit"
)]
pub(crate) fn year_hit_geometry(_app: &App, _area: Rect) -> Option<CalendarHitGeometry> {
    Some(CalendarHitGeometry::Year(YearHitGeometry {
        cells: Vec::new(),
    }))
}
