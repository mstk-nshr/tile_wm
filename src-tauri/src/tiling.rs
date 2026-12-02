use serde::{Deserialize, Serialize};

pub const DEFAULT_TILE_LAYOUTS: [&str; 3] = ["lr_left", "lr_split_r_main_l", "grid4_tl"];

/// Ordered fallback list used when a slot in `config.tile_layouts` is empty or invalid.
pub const FALLBACK_TILE_LAYOUTS: [&str; 16] = [
    "lr_left",
    "lr_split_r_main_l",
    "grid4_tl",
    "col3_split_r",
    "col3_split_c",
    "col3_split_lr",
    "tb_top",
    "tb_bottom",
    "lr_right",
    "lr_split_l_main_r",
    "tb_split_t_main_b",
    "tb_split_b_main_t",
    "grid4_tr",
    "col3_split_l",
    "col3_split_cr",
    "col3_split_cl",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TilingMode {
    Free,
    /// 上下2分割（上がmain-window）
    TbTop,
    /// 上下2分割（下がmain-window）
    TbBottom,
    /// 左右2分割（左がmain-window）
    #[serde(alias = "2windows")]
    LrLeft,
    /// 左右2分割（右がmain-window）
    LrRight,
    /// 左右2分割し、左を上下2分割（右がmain-window）
    LrSplitLMainR,
    /// 左右2分割し、右を上下2分割（左がmain-window）
    #[serde(alias = "3windows")]
    LrSplitRMainL,
    /// 上下2分割し、上を左右2分割（下がmain-window）
    TbSplitTMainB,
    /// 上下2分割し、下を左右2分割（上がmain-window）
    TbSplitBMainT,
    /// 4分割（左上がmain-window）
    #[serde(alias = "4windows")]
    Grid4Tl,
    /// 4分割（右上がmain-window）
    Grid4Tr,
    /// 縦方向に3分割し、右端を上下2分割（中央がmain-window）
    Col3SplitR,
    /// 縦方向に3分割し、中央を上下2分割（中央上がmain-window）
    Col3SplitC,
    /// 縦方向に3分割し、左端を上下2分割（中央がmain-window）
    Col3SplitL,
    /// 縦方向に3分割し、中央および右端を上下2分割（中央上がmain-window）
    Col3SplitCr,
    /// 縦方向に3分割し、中央および左端を上下2分割（中央上がmain-window）
    Col3SplitCl,
    /// 縦方向に3分割し、左端および右端を上下2分割（中央がmain-window）
    Col3SplitLr,
}

impl TilingMode {
    /// Parse a non-Free layout ID string (e.g. `"lr_left"`, `"col3_split_r"`).
    /// Also accepts legacy aliases (`"2windows"`, `"3windows"`, `"4windows"`).
    pub fn from_layout_id(id: &str) -> Option<Self> {
        match id {
            "tb_top" => Some(Self::TbTop),
            "tb_bottom" => Some(Self::TbBottom),
            "lr_left" | "2windows" => Some(Self::LrLeft),
            "lr_right" => Some(Self::LrRight),
            "lr_split_l_main_r" => Some(Self::LrSplitLMainR),
            "lr_split_r_main_l" | "3windows" => Some(Self::LrSplitRMainL),
            "tb_split_t_main_b" => Some(Self::TbSplitTMainB),
            "tb_split_b_main_t" => Some(Self::TbSplitBMainT),
            "grid4_tl" | "4windows" => Some(Self::Grid4Tl),
            "grid4_tr" => Some(Self::Grid4Tr),
            "col3_split_r" => Some(Self::Col3SplitR),
            "col3_split_c" => Some(Self::Col3SplitC),
            "col3_split_l" => Some(Self::Col3SplitL),
            "col3_split_cr" => Some(Self::Col3SplitCr),
            "col3_split_cl" => Some(Self::Col3SplitCl),
            "col3_split_lr" => Some(Self::Col3SplitLr),
            _ => None,
        }
    }

    /// Canonical snake_case ID string for this mode.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::TbTop => "tb_top",
            Self::TbBottom => "tb_bottom",
            Self::LrLeft => "lr_left",
            Self::LrRight => "lr_right",
            Self::LrSplitLMainR => "lr_split_l_main_r",
            Self::LrSplitRMainL => "lr_split_r_main_l",
            Self::TbSplitTMainB => "tb_split_t_main_b",
            Self::TbSplitBMainT => "tb_split_b_main_t",
            Self::Grid4Tl => "grid4_tl",
            Self::Grid4Tr => "grid4_tr",
            Self::Col3SplitR => "col3_split_r",
            Self::Col3SplitC => "col3_split_c",
            Self::Col3SplitL => "col3_split_l",
            Self::Col3SplitCr => "col3_split_cr",
            Self::Col3SplitCl => "col3_split_cl",
            Self::Col3SplitLr => "col3_split_lr",
        }
    }
}

/// Represents a tiled window region
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileRegion {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Active (and possibly drag-resized) tile layout stored per virtual desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveTileLayout {
    pub mode: TilingMode,
    pub tiles: Vec<TileRegion>,
    /// True when the user has manually adjusted tile boundaries by dragging an inner-spacing divider.
    pub customized: bool,
}

/// Axis of an inner-spacing divider between tiled windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpacingAxis {
    /// Vertical strip between left and right tiles (dragged horizontally).
    Vertical,
    /// Horizontal strip between top and bottom tiles (dragged vertically).
    Horizontal,
}

/// Draggable inner-spacing strip separating two groups of adjacent tiles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpacingDivider {
    pub axis: SpacingAxis,
    /// Physical pixel bounds of the inner-spacing rectangle.
    pub rect: TileRegion,
    /// Tile indices whose right edge (Vertical) or bottom edge (Horizontal) borders this divider.
    pub before_indices: Vec<usize>,
    /// Tile indices whose left edge (Vertical) or top edge (Horizontal) borders this divider.
    pub after_indices: Vec<usize>,
}

/// Minimum allowed width (px) for a resized tile.
pub const MIN_TILE_WIDTH: i32 = 160;

impl TilingMode {
    /// Returns `(merge_collinear_vertical, merge_collinear_horizontal)` for spacing detection.
    /// - Grid4 merges both aligned vertical and horizontal lines across the grid.
    /// - 3-column layouts merge vertical column boundaries across split rows, while keeping
    ///   horizontal splits inside each column independent.
    pub fn spacing_merge_flags(&self) -> (bool, bool) {
        match self {
            Self::Col3SplitR
            | Self::Col3SplitC
            | Self::Col3SplitL
            | Self::Col3SplitCr
            | Self::Col3SplitCl
            | Self::Col3SplitLr => (true, false),
            _ => (true, true),
        }
    }
}

/// Compute all draggable inner-spacing dividers for the current `tiles` in `mode`.
pub fn compute_spacings(
    mode: TilingMode,
    tiles: &[TileRegion],
    inner_spacing: i32,
) -> Vec<SpacingDivider> {
    if mode == TilingMode::Free || inner_spacing <= 0 || tiles.len() < 2 {
        return Vec::new();
    }

    let (merge_v, merge_h) = mode.spacing_merge_flags();
    let mut dividers = Vec::new();
    dividers.extend(find_axis_dividers(
        tiles,
        inner_spacing,
        SpacingAxis::Vertical,
        merge_v,
    ));
    dividers.extend(find_axis_dividers(
        tiles,
        inner_spacing,
        SpacingAxis::Horizontal,
        merge_h,
    ));
    dividers
}

fn find_axis_dividers(
    tiles: &[TileRegion],
    sp: i32,
    axis: SpacingAxis,
    merge_collinear: bool,
) -> Vec<SpacingDivider> {
    let primary_start = |t: &TileRegion| match axis {
        SpacingAxis::Vertical => t.x,
        SpacingAxis::Horizontal => t.y,
    };
    let primary_end = |t: &TileRegion| match axis {
        SpacingAxis::Vertical => t.x + t.width,
        SpacingAxis::Horizontal => t.y + t.height,
    };
    let cross_start = |t: &TileRegion| match axis {
        SpacingAxis::Vertical => t.y,
        SpacingAxis::Horizontal => t.x,
    };
    let cross_end = |t: &TileRegion| match axis {
        SpacingAxis::Vertical => t.y + t.height,
        SpacingAxis::Horizontal => t.x + t.width,
    };

    // Collect sorted unique candidate gap start positions (where a before-tile ends
    // and an after-tile starts at `gap + sp`).
    let mut candidate_gaps: Vec<i32> = Vec::new();
    for (i, a) in tiles.iter().enumerate() {
        let gap = primary_end(a);
        let has_opposite = tiles.iter().enumerate().any(|(j, b)| {
            i != j
                && primary_start(b) == gap + sp
                && cross_start(a) < cross_end(b)
                && cross_start(b) < cross_end(a)
        });
        if has_opposite && !candidate_gaps.contains(&gap) {
            candidate_gaps.push(gap);
        }
    }
    candidate_gaps.sort_unstable();

    let mut result = Vec::new();

    for gap in candidate_gaps {
        let before_all: Vec<usize> = tiles
            .iter()
            .enumerate()
            .filter(|(_, t)| primary_end(t) == gap)
            .map(|(i, _)| i)
            .collect();
        let after_all: Vec<usize> = tiles
            .iter()
            .enumerate()
            .filter(|(_, t)| primary_start(t) == gap + sp)
            .map(|(i, _)| i)
            .collect();

        // Build nodes: (is_before, tile_idx)
        let mut nodes: Vec<(bool, usize)> = Vec::with_capacity(before_all.len() + after_all.len());
        for &idx in &before_all {
            nodes.push((true, idx));
        }
        for &idx in &after_all {
            nodes.push((false, idx));
        }

        let mut visited = vec![false; nodes.len()];
        for start in 0..nodes.len() {
            if visited[start] {
                continue;
            }
            visited[start] = true;
            let mut queue = vec![start];
            let mut comp_before = Vec::new();
            let mut comp_after = Vec::new();

            while let Some(u) = queue.pop() {
                let (u_before, u_idx) = nodes[u];
                if u_before {
                    comp_before.push(u_idx);
                } else {
                    comp_after.push(u_idx);
                }
                let u_tile = &tiles[u_idx];
                let u_c0 = cross_start(u_tile);
                let u_c1 = cross_end(u_tile);

                for v in 0..nodes.len() {
                    if visited[v] {
                        continue;
                    }
                    let (v_before, v_idx) = nodes[v];
                    let v_tile = &tiles[v_idx];
                    let v_c0 = cross_start(v_tile);
                    let v_c1 = cross_end(v_tile);

                    let connected = if merge_collinear {
                        // Connect if intervals overlap or are separated by at most `sp`,
                        // provided no other tile cuts across the gap strip between them.
                        let within_bridge = u_c0 <= v_c1 + sp && v_c0 <= u_c1 + sp;
                        if !within_bridge {
                            false
                        } else {
                            let bridge_lo = u_c1.min(v_c1);
                            let bridge_hi = u_c0.max(v_c0);
                            if bridge_lo < bridge_hi {
                                // Ensure no tile spans across [gap, gap + sp] in the bridge region.
                                !tiles.iter().any(|other| {
                                    primary_start(other) < gap + sp
                                        && primary_end(other) > gap
                                        && cross_start(other) < bridge_hi
                                        && cross_end(other) > bridge_lo
                                })
                            } else {
                                true
                            }
                        }
                    } else {
                        // Strict overlap between opposite sides only.
                        u_before != v_before && u_c0 < v_c1 && v_c0 < u_c1
                    };

                    if connected {
                        visited[v] = true;
                        queue.push(v);
                    }
                }
            }

            if comp_before.is_empty() || comp_after.is_empty() {
                continue;
            }

            comp_before.sort_unstable();
            comp_after.sort_unstable();

            let mut min_c = i32::MAX;
            let mut max_c = i32::MIN;
            for &idx in comp_before.iter().chain(comp_after.iter()) {
                min_c = min_c.min(cross_start(&tiles[idx]));
                max_c = max_c.max(cross_end(&tiles[idx]));
            }
            if max_c <= min_c {
                continue;
            }

            let divider_rect = match axis {
                SpacingAxis::Vertical => rect(gap, min_c, sp, max_c - min_c),
                SpacingAxis::Horizontal => rect(min_c, gap, max_c - min_c, sp),
            };

            result.push(SpacingDivider {
                axis,
                rect: divider_rect,
                before_indices: comp_before,
                after_indices: comp_after,
            });
        }
    }

    result
}

/// Compute the inclusive `[min_delta, max_delta]` drag range (in physical pixels) for `divider`
/// so that every adjacent tile respects its minimum width/height constraints.
/// `main_min_height` applies to tile index 0 (allows reserving extra room for `stack_bar`).
pub fn compute_divider_drag_bounds(
    tiles: &[TileRegion],
    divider: &SpacingDivider,
    min_width: i32,
    min_height: i32,
    main_min_height: i32,
) -> (i32, i32) {
    let min_w = min_width.max(60);
    let min_h_for = |idx: usize| {
        if idx == 0 {
            main_min_height.max(min_height).max(60)
        } else {
            min_height.max(60)
        }
    };

    let mut min_delta = i32::MIN;
    let mut max_delta = i32::MAX;

    match divider.axis {
        SpacingAxis::Vertical => {
            for &i in &divider.before_indices {
                if let Some(t) = tiles.get(i) {
                    min_delta = min_delta.max(min_w - t.width);
                }
            }
            for &j in &divider.after_indices {
                if let Some(t) = tiles.get(j) {
                    max_delta = max_delta.min(t.width - min_w);
                }
            }
        }
        SpacingAxis::Horizontal => {
            for &i in &divider.before_indices {
                if let Some(t) = tiles.get(i) {
                    min_delta = min_delta.max(min_h_for(i) - t.height);
                }
            }
            for &j in &divider.after_indices {
                if let Some(t) = tiles.get(j) {
                    max_delta = max_delta.min(t.height - min_h_for(j));
                }
            }
        }
    }

    let min_delta = if min_delta == i32::MIN { 0 } else { min_delta.min(0) };
    let max_delta = if max_delta == i32::MAX { 0 } else { max_delta.max(0) };
    (min_delta, max_delta)
}

/// Apply a clamped pixel `delta` from dragging `divider` to `tiles` in-place.
/// Returns `true` if any tile changed.
pub fn apply_spacing_delta(
    tiles: &mut [TileRegion],
    divider: &SpacingDivider,
    delta: i32,
) -> bool {
    if delta == 0 {
        return false;
    }
    let valid_indices = divider
        .before_indices
        .iter()
        .chain(divider.after_indices.iter())
        .all(|&idx| idx < tiles.len());
    if !valid_indices {
        return false;
    }

    match divider.axis {
        SpacingAxis::Vertical => {
            for &i in &divider.before_indices {
                tiles[i].width += delta;
            }
            for &j in &divider.after_indices {
                tiles[j].x += delta;
                tiles[j].width -= delta;
            }
        }
        SpacingAxis::Horizontal => {
            for &i in &divider.before_indices {
                tiles[i].height += delta;
            }
            for &j in &divider.after_indices {
                tiles[j].y += delta;
                tiles[j].height -= delta;
            }
        }
    }
    true
}

/// Calculate tile regions for a given monitor work area and tiling mode
pub struct TilingConfig {
    pub monitor_x: i32,
    pub monitor_y: i32,
    pub monitor_w: i32,
    pub monitor_h: i32,
    pub split_ratio_x: i32,
    pub split_ratio_y: i32,
    /// Retained for compatibility; individual layouts encode their own main-window position.
    #[allow(dead_code)]
    pub flip_main: bool,
    pub top_spacing: i32,
    pub bottom_spacing: i32,
    pub left_spacing: i32,
    pub right_spacing: i32,
    pub inner_spacing: i32,
}

fn rect(x: i32, y: i32, width: i32, height: i32) -> TileRegion {
    TileRegion {
        x,
        y,
        width,
        height,
    }
}

/// Compute all tile slots for `mode`, ordered with `tiles[0]` as the main-window region,
/// then truncate to `window_count.max(1)` so layouts preserve their spatial identity when
/// fewer windows are open than slots available.
pub fn calculate_tiles(
    mode: TilingMode,
    config: TilingConfig,
    window_count: usize,
) -> Vec<TileRegion> {
    if mode == TilingMode::Free {
        return vec![];
    }

    // Work area with outer spacing applied
    let wx = config.monitor_x + config.left_spacing;
    let wy = config.monitor_y + config.top_spacing;
    let ww = config.monitor_w - config.left_spacing - config.right_spacing;
    let wh = config.monitor_h - config.top_spacing - config.bottom_spacing;
    let sp = config.inner_spacing;

    let ratio_x = config.split_ratio_x as f64 / 100.0;
    let ratio_y = config.split_ratio_y as f64 / 100.0;

    // 2-way split helpers
    let avail_w2 = ww - sp;
    let main_w2 = (avail_w2 as f64 * ratio_x) as i32;
    let sub_w2 = avail_w2 - main_w2;

    let avail_h2 = wh - sp;
    let main_h2 = (avail_h2 as f64 * ratio_y) as i32;
    let sub_h2 = avail_h2 - main_h2;

    // 3-column helpers: center takes split_ratio_x, left and right share the remainder equally
    let avail_w3 = ww - 2 * sp;
    let col_c_w = (avail_w3 as f64 * ratio_x) as i32;
    let col_l_w = (avail_w3 - col_c_w) / 2;
    let col_r_w = avail_w3 - col_c_w - col_l_w;
    let col_l_x = wx;
    let col_c_x = col_l_x + col_l_w + sp;
    let col_r_x = col_c_x + col_c_w + sp;

    let mut tiles = match mode {
        TilingMode::Free => unreachable!(),

        // 1. 上下2分割（上がmain）
        TilingMode::TbTop => vec![
            rect(wx, wy, ww, main_h2),
            rect(wx, wy + main_h2 + sp, ww, sub_h2),
        ],

        // 2. 上下2分割（下がmain）
        TilingMode::TbBottom => vec![
            rect(wx, wy + sub_h2 + sp, ww, main_h2),
            rect(wx, wy, ww, sub_h2),
        ],

        // 3. 左右2分割（左がmain）
        TilingMode::LrLeft => vec![
            rect(wx, wy, main_w2, wh),
            rect(wx + main_w2 + sp, wy, sub_w2, wh),
        ],

        // 4. 左右2分割（右がmain）
        TilingMode::LrRight => vec![
            rect(wx + sub_w2 + sp, wy, main_w2, wh),
            rect(wx, wy, sub_w2, wh),
        ],

        // 5. 左右2分割し、左を上下2分割（右がmain）
        TilingMode::LrSplitLMainR => vec![
            rect(wx + sub_w2 + sp, wy, main_w2, wh),
            rect(wx, wy, sub_w2, main_h2),
            rect(wx, wy + main_h2 + sp, sub_w2, sub_h2),
        ],

        // 6. 左右2分割し、右を上下2分割（左がmain）
        TilingMode::LrSplitRMainL => vec![
            rect(wx, wy, main_w2, wh),
            rect(wx + main_w2 + sp, wy, sub_w2, main_h2),
            rect(wx + main_w2 + sp, wy + main_h2 + sp, sub_w2, sub_h2),
        ],

        // 7. 上下2分割し、上を左右2分割（下がmain）
        TilingMode::TbSplitTMainB => vec![
            rect(wx, wy + sub_h2 + sp, ww, main_h2),
            rect(wx, wy, main_w2, sub_h2),
            rect(wx + main_w2 + sp, wy, sub_w2, sub_h2),
        ],

        // 8. 上下2分割し、下を左右2分割（上がmain）
        TilingMode::TbSplitBMainT => vec![
            rect(wx, wy, ww, main_h2),
            rect(wx, wy + main_h2 + sp, main_w2, sub_h2),
            rect(wx + main_w2 + sp, wy + main_h2 + sp, sub_w2, sub_h2),
        ],

        // 9. 4分割（左上がmain）
        TilingMode::Grid4Tl => vec![
            rect(wx, wy, main_w2, main_h2),
            rect(wx + main_w2 + sp, wy, sub_w2, main_h2),
            rect(wx, wy + main_h2 + sp, main_w2, sub_h2),
            rect(wx + main_w2 + sp, wy + main_h2 + sp, sub_w2, sub_h2),
        ],

        // 10. 4分割（右上がmain）
        TilingMode::Grid4Tr => vec![
            rect(wx + sub_w2 + sp, wy, main_w2, main_h2),
            rect(wx, wy, sub_w2, main_h2),
            rect(wx + sub_w2 + sp, wy + main_h2 + sp, main_w2, sub_h2),
            rect(wx, wy + main_h2 + sp, sub_w2, sub_h2),
        ],

        // 11. 縦方向に3分割し、右端を上下2分割（中央がmain）
        TilingMode::Col3SplitR => vec![
            rect(col_c_x, wy, col_c_w, wh),
            rect(col_l_x, wy, col_l_w, wh),
            rect(col_r_x, wy, col_r_w, main_h2),
            rect(col_r_x, wy + main_h2 + sp, col_r_w, sub_h2),
        ],

        // 12. 縦方向に3分割し、中央を上下2分割（中央上がmain）
        TilingMode::Col3SplitC => vec![
            rect(col_c_x, wy, col_c_w, main_h2),
            rect(col_c_x, wy + main_h2 + sp, col_c_w, sub_h2),
            rect(col_l_x, wy, col_l_w, wh),
            rect(col_r_x, wy, col_r_w, wh),
        ],

        // 13. 縦方向に3分割し、左端を上下2分割（中央がmain）
        TilingMode::Col3SplitL => vec![
            rect(col_c_x, wy, col_c_w, wh),
            rect(col_r_x, wy, col_r_w, wh),
            rect(col_l_x, wy, col_l_w, main_h2),
            rect(col_l_x, wy + main_h2 + sp, col_l_w, sub_h2),
        ],

        // 14. 縦方向に3分割し、中央および右端を上下2分割（中央上がmain）
        TilingMode::Col3SplitCr => vec![
            rect(col_c_x, wy, col_c_w, main_h2),
            rect(col_c_x, wy + main_h2 + sp, col_c_w, sub_h2),
            rect(col_l_x, wy, col_l_w, wh),
            rect(col_r_x, wy, col_r_w, main_h2),
            rect(col_r_x, wy + main_h2 + sp, col_r_w, sub_h2),
        ],

        // 15. 縦方向に3分割し、中央および左端を上下2分割（中央上がmain）
        TilingMode::Col3SplitCl => vec![
            rect(col_c_x, wy, col_c_w, main_h2),
            rect(col_c_x, wy + main_h2 + sp, col_c_w, sub_h2),
            rect(col_r_x, wy, col_r_w, wh),
            rect(col_l_x, wy, col_l_w, main_h2),
            rect(col_l_x, wy + main_h2 + sp, col_l_w, sub_h2),
        ],

        // 16. 縦方向に3分割し、左端および右端を上下2分割（中央がmain）
        TilingMode::Col3SplitLr => vec![
            rect(col_c_x, wy, col_c_w, wh),
            rect(col_l_x, wy, col_l_w, main_h2),
            rect(col_l_x, wy + main_h2 + sp, col_l_w, sub_h2),
            rect(col_r_x, wy, col_r_w, main_h2),
            rect(col_r_x, wy + main_h2 + sp, col_r_w, sub_h2),
        ],
    };

    tiles.truncate(window_count.max(1));
    tiles
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_cfg(ratio_x: i32, ratio_y: i32) -> TilingConfig {
        TilingConfig {
            monitor_x: 0,
            monitor_y: 0,
            monitor_w: 1920,
            monitor_h: 1080,
            split_ratio_x: ratio_x,
            split_ratio_y: ratio_y,
            flip_main: false,
            top_spacing: 40,
            bottom_spacing: 10,
            left_spacing: 10,
            right_spacing: 10,
            inner_spacing: 10,
        }
    }

    fn rects_overlap(a: &TileRegion, b: &TileRegion) -> bool {
        a.x < b.x + b.width
            && a.x + a.width > b.x
            && a.y < b.y + b.height
            && a.y + a.height > b.y
    }

    #[test]
    fn all_16_layouts_fit_work_area_and_do_not_overlap() {
        let cases = [
            (TilingMode::TbTop, 2),
            (TilingMode::TbBottom, 2),
            (TilingMode::LrLeft, 2),
            (TilingMode::LrRight, 2),
            (TilingMode::LrSplitLMainR, 3),
            (TilingMode::LrSplitRMainL, 3),
            (TilingMode::TbSplitTMainB, 3),
            (TilingMode::TbSplitBMainT, 3),
            (TilingMode::Grid4Tl, 4),
            (TilingMode::Grid4Tr, 4),
            (TilingMode::Col3SplitR, 4),
            (TilingMode::Col3SplitC, 4),
            (TilingMode::Col3SplitL, 4),
            (TilingMode::Col3SplitCr, 5),
            (TilingMode::Col3SplitCl, 5),
            (TilingMode::Col3SplitLr, 5),
        ];

        for (mode, expected_slots) in cases {
            let tiles = calculate_tiles(mode, test_cfg(60, 55), 10);
            assert_eq!(tiles.len(), expected_slots, "slot count for {:?}", mode);

            for (i, t) in tiles.iter().enumerate() {
                assert!(t.width > 0 && t.height > 0, "{:?}[{}] non-positive", mode, i);
                assert!(t.x >= 10 && t.x + t.width <= 1910, "{:?}[{}] x out of bounds", mode, i);
                assert!(t.y >= 40 && t.y + t.height <= 1070, "{:?}[{}] y out of bounds", mode, i);
                for (j, other) in tiles.iter().enumerate().skip(i + 1) {
                    assert!(
                        !rects_overlap(t, other),
                        "{:?} tiles {} and {} overlap: {:?} vs {:?}",
                        mode,
                        i,
                        j,
                        t,
                        other
                    );
                }
            }

            // Fewer windows than slots truncates cleanly
            let one = calculate_tiles(mode, test_cfg(60, 55), 1);
            assert_eq!(one.len(), 1);
            assert_eq!(one[0], tiles[0]);
        }
    }

    #[test]
    fn main_window_positions_match_specification() {
        // tb_top: main on top, tb_bottom: main on bottom
        let tb_top = calculate_tiles(TilingMode::TbTop, test_cfg(50, 60), 2);
        assert_eq!(tb_top[0].y, 40);
        assert!(tb_top[0].y < tb_top[1].y);

        let tb_bot = calculate_tiles(TilingMode::TbBottom, test_cfg(50, 60), 2);
        assert!(tb_bot[0].y > tb_bot[1].y);
        assert_eq!(tb_bot[0].height, tb_top[0].height);

        // lr_left vs lr_right
        let lr_l = calculate_tiles(TilingMode::LrLeft, test_cfg(60, 50), 2);
        let lr_r = calculate_tiles(TilingMode::LrRight, test_cfg(60, 50), 2);
        assert!(lr_l[0].x < lr_l[1].x);
        assert!(lr_r[0].x > lr_r[1].x);
        assert_eq!(lr_l[0].width, lr_r[0].width);

        // col3_split_c: main is center-top
        let c3c = calculate_tiles(TilingMode::Col3SplitC, test_cfg(50, 55), 4);
        assert_eq!(c3c[0].x, c3c[1].x); // center-top & center-bottom aligned
        assert!(c3c[0].y < c3c[1].y);
        assert!(c3c[2].x < c3c[0].x); // left is left of center
        assert!(c3c[3].x > c3c[0].x); // right is right of center

        // col3_split_lr: main is center full-height
        let c3lr = calculate_tiles(TilingMode::Col3SplitLr, test_cfg(50, 50), 5);
        assert_eq!(c3lr[0].height, 1030);
        assert!(c3lr[1].x < c3lr[0].x && c3lr[2].x < c3lr[0].x);
        assert!(c3lr[3].x > c3lr[0].x && c3lr[4].x > c3lr[0].x);
    }

    #[test]
    fn serde_and_legacy_aliases_work() {
        assert_eq!(
            serde_json::from_str::<TilingMode>("\"2windows\"").unwrap(),
            TilingMode::LrLeft
        );
        assert_eq!(
            serde_json::from_str::<TilingMode>("\"3windows\"").unwrap(),
            TilingMode::LrSplitRMainL
        );
        assert_eq!(
            serde_json::from_str::<TilingMode>("\"4windows\"").unwrap(),
            TilingMode::Grid4Tl
        );
        assert_eq!(
            serde_json::to_string(&TilingMode::Col3SplitCr).unwrap(),
            "\"col3_split_cr\""
        );
        assert_eq!(TilingMode::from_layout_id("free"), None);
        assert_eq!(
            TilingMode::from_layout_id("col3_split_lr"),
            Some(TilingMode::Col3SplitLr)
        );
    }

    #[test]
    fn compute_spacings_covers_all_16_layouts_with_expected_dividers() {
        // (mode, expected_vertical_count, expected_horizontal_count)
        let cases = [
            (TilingMode::TbTop, 0, 1),
            (TilingMode::TbBottom, 0, 1),
            (TilingMode::LrLeft, 1, 0),
            (TilingMode::LrRight, 1, 0),
            (TilingMode::LrSplitLMainR, 1, 1),
            (TilingMode::LrSplitRMainL, 1, 1),
            (TilingMode::TbSplitTMainB, 1, 1),
            (TilingMode::TbSplitBMainT, 1, 1),
            (TilingMode::Grid4Tl, 1, 1),
            (TilingMode::Grid4Tr, 1, 1),
            (TilingMode::Col3SplitR, 2, 1),
            (TilingMode::Col3SplitC, 2, 1),
            (TilingMode::Col3SplitL, 2, 1),
            (TilingMode::Col3SplitCr, 2, 2),
            (TilingMode::Col3SplitCl, 2, 2),
            (TilingMode::Col3SplitLr, 2, 2),
        ];

        for (mode, exp_v, exp_h) in cases {
            let tiles = calculate_tiles(mode, test_cfg(50, 50), 10);
            let divs = compute_spacings(mode, &tiles, 10);
            let v_count = divs.iter().filter(|d| d.axis == SpacingAxis::Vertical).count();
            let h_count = divs.iter().filter(|d| d.axis == SpacingAxis::Horizontal).count();
            assert_eq!(
                (v_count, h_count),
                (exp_v, exp_h),
                "divider counts for {:?}: {:?}",
                mode,
                divs
            );

            // Dragging every divider by +40px and -40px must preserve non-overlap & work-area bounds
            for div in &divs {
                for delta in [40, -40] {
                    let mut moved = tiles.clone();
                    let (min_d, max_d) = compute_divider_drag_bounds(&moved, div, 160, 220, 260);
                    let clamped = delta.clamp(min_d, max_d);
                    assert!(apply_spacing_delta(&mut moved, div, clamped));
                    for (i, t) in moved.iter().enumerate() {
                        assert!(t.width >= 160 && t.height >= 220, "{:?}[{}] too small", mode, i);
                        assert!(t.x >= 10 && t.x + t.width <= 1910);
                        assert!(t.y >= 40 && t.y + t.height <= 1070);
                        for (j, other) in moved.iter().enumerate().skip(i + 1) {
                            assert!(
                                !rects_overlap(t, other),
                                "{:?} tiles {} and {} overlapped after delta {}",
                                mode,
                                i,
                                j,
                                clamped
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn grid4_merges_full_vertical_and_horizontal_lines() {
        let tiles = calculate_tiles(TilingMode::Grid4Tl, test_cfg(50, 50), 4);
        let divs = compute_spacings(TilingMode::Grid4Tl, &tiles, 10);
        assert_eq!(divs.len(), 2);

        let v = divs.iter().find(|d| d.axis == SpacingAxis::Vertical).unwrap();
        assert_eq!(v.rect.y, 40);
        assert_eq!(v.rect.height, 1030);
        assert_eq!(v.rect.width, 10);
        assert_eq!(v.before_indices, vec![0, 2]);
        assert_eq!(v.after_indices, vec![1, 3]);

        let h = divs.iter().find(|d| d.axis == SpacingAxis::Horizontal).unwrap();
        assert_eq!(h.rect.x, 10);
        assert_eq!(h.rect.width, 1900);
        assert_eq!(h.rect.height, 10);
        assert_eq!(h.before_indices, vec![0, 1]);
        assert_eq!(h.after_indices, vec![2, 3]);
    }

    #[test]
    fn col3_split_cr_has_unified_column_dividers_and_independent_horizontal_splits() {
        let mut tiles = calculate_tiles(TilingMode::Col3SplitCr, test_cfg(50, 50), 5);
        // Tiles: 0=CT, 1=CB, 2=L, 3=RT, 4=RB
        let divs = compute_spacings(TilingMode::Col3SplitCr, &tiles, 10);

        let v_divs: Vec<_> = divs.iter().filter(|d| d.axis == SpacingAxis::Vertical).collect();
        assert_eq!(v_divs.len(), 2);
        // Left | Center (full height)
        assert_eq!(v_divs[0].rect.height, 1030);
        assert_eq!(v_divs[0].before_indices, vec![2]);
        assert_eq!(v_divs[0].after_indices, vec![0, 1]);
        // Center | Right (full height)
        assert_eq!(v_divs[1].rect.height, 1030);
        assert_eq!(v_divs[1].before_indices, vec![0, 1]);
        assert_eq!(v_divs[1].after_indices, vec![3, 4]);

        let h_divs: Vec<_> = divs.iter().filter(|d| d.axis == SpacingAxis::Horizontal).collect();
        assert_eq!(h_divs.len(), 2);
        // Center horizontal split only affects [0] and [1]
        let h_center = h_divs.iter().find(|d| d.before_indices == vec![0]).unwrap();
        assert_eq!(h_center.after_indices, vec![1]);
        assert_eq!(h_center.rect.x, tiles[0].x);
        assert_eq!(h_center.rect.width, tiles[0].width);
        // Right horizontal split only affects [3] and [4]
        let h_right = h_divs.iter().find(|d| d.before_indices == vec![3]).unwrap();
        assert_eq!(h_right.after_indices, vec![4]);
        assert_eq!(h_right.rect.x, tiles[3].x);
        assert_eq!(h_right.rect.width, tiles[3].width);

        // Drag Center horizontal split down by 80px -> Right column must remain untouched
        let rt_before = tiles[3].clone();
        let rb_before = tiles[4].clone();
        assert!(apply_spacing_delta(&mut tiles, h_center, 80));
        assert_eq!(tiles[3], rt_before);
        assert_eq!(tiles[4], rb_before);
        assert_eq!(tiles[0].height, rt_before.height + 80);
        assert_eq!(tiles[1].height, rb_before.height - 80);

        // Recomputing spacings after independent horizontal drag still preserves full-height C|R vertical divider
        let divs_after = compute_spacings(TilingMode::Col3SplitCr, &tiles, 10);
        let v_after: Vec<_> = divs_after
            .iter()
            .filter(|d| d.axis == SpacingAxis::Vertical)
            .collect();
        assert_eq!(v_after.len(), 2);
        assert_eq!(v_after[1].before_indices, vec![0, 1]);
        assert_eq!(v_after[1].after_indices, vec![3, 4]);
    }

    #[test]
    fn drag_bounds_respect_min_dimensions_and_stack_bar_main_height() {
        let tiles = calculate_tiles(TilingMode::TbTop, test_cfg(50, 50), 2);
        // work_h = 1030, sp = 10 -> top = 510, bottom = 510
        let divs = compute_spacings(TilingMode::TbTop, &tiles, 10);
        assert_eq!(divs.len(), 1);

        // Normal min_height = 220, main_min_height (with 28px stack bar) = 248
        let (min_d, max_d) = compute_divider_drag_bounds(&tiles, &divs[0], 160, 220, 248);
        assert_eq!(min_d, 248 - 510);
        assert_eq!(max_d, 510 - 220);

        // Zero spacing or single window -> no dividers
        assert!(compute_spacings(TilingMode::LrLeft, &tiles[..1], 10).is_empty());
        assert!(compute_spacings(TilingMode::LrLeft, &tiles, 0).is_empty());
        assert!(compute_spacings(TilingMode::Free, &tiles, 10).is_empty());
    }
}
