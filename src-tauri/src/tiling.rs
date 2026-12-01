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
}
