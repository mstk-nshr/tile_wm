export const DEFAULT_TILE_LAYOUTS = [
  "lr_left",
  "lr_split_r_main_l",
  "grid4_tl",
];

export const TILE_LAYOUTS = [
  { id: "tb_top", label: "上下2分割（上メイン）", icon: "/icons/layout_tb_top.png" },
  { id: "tb_bottom", label: "上下2分割（下メイン）", icon: "/icons/layout_tb_bottom.png" },
  { id: "lr_left", label: "左右2分割（左メイン）", icon: "/icons/layout_lr_left.png" },
  { id: "lr_right", label: "左右2分割（右メイン）", icon: "/icons/layout_lr_right.png" },
  { id: "lr_split_l_main_r", label: "左右2分割・左上下（右メイン）", icon: "/icons/layout_lr_split_l_main_r.png" },
  { id: "lr_split_r_main_l", label: "左右2分割・右上下（左メイン）", icon: "/icons/layout_lr_split_r_main_l.png" },
  { id: "tb_split_t_main_b", label: "上下2分割・上左右（下メイン）", icon: "/icons/layout_tb_split_t_main_b.png" },
  { id: "tb_split_b_main_t", label: "上下2分割・下左右（上メイン）", icon: "/icons/layout_tb_split_b_main_t.png" },
  { id: "grid4_tl", label: "4分割（左上メイン）", icon: "/icons/layout_grid4_tl.png" },
  { id: "grid4_tr", label: "4分割（右上メイン）", icon: "/icons/layout_grid4_tr.png" },
  { id: "col3_split_r", label: "縦3分割・右上下（中央メイン）", icon: "/icons/layout_col3_split_r.png" },
  { id: "col3_split_c", label: "縦3分割・中央上下（中央上メイン）", icon: "/icons/layout_col3_split_c.png" },
  { id: "col3_split_l", label: "縦3分割・左上下（中央メイン）", icon: "/icons/layout_col3_split_l.png" },
  { id: "col3_split_cr", label: "縦3分割・中央/右上下（中央上メイン）", icon: "/icons/layout_col3_split_cr.png" },
  { id: "col3_split_cl", label: "縦3分割・中央/左上下（中央上メイン）", icon: "/icons/layout_col3_split_cl.png" },
  { id: "col3_split_lr", label: "縦3分割・左/右上下（中央メイン）", icon: "/icons/layout_col3_split_lr.png" },
];

const LAYOUT_MAP = new Map(TILE_LAYOUTS.map((item) => [item.id, item]));

export function getLayoutMeta(id) {
  return LAYOUT_MAP.get(id) || LAYOUT_MAP.get(DEFAULT_TILE_LAYOUTS[0]);
}
