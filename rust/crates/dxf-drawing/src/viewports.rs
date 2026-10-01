//! `_draw_viewports()` of `frontend.py`: which viewports get drawn, in order.

/// `status` is `None` if the attribute is not set (DXF default 0, but
/// `dxf.get("status", 1)` yields 1). Returns the indices of the drawn viewports.
pub fn select_viewports(status: &[Option<i64>]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..status.len()).collect();
    order.sort_by_key(|&i| status[i].unwrap_or(0));
    order.retain(|&i| status[i].unwrap_or(0) > 0);
    if let Some(&first) = order.first() {
        if status[first].unwrap_or(1) == 1 {
            order.remove(0);
        }
    }
    order
}
