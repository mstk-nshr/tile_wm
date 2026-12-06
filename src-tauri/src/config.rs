use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use toml_edit::{Array, ArrayOfTables, Document, Item, Table, Value};

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct AppConfig {
    pub path: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_dir: Option<String>,
    /// Non-empty => this entry is a folder containing these apps (path is unused).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<AppConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct WindowGroupWindow {
    pub path: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_dir: Option<String>,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct WindowGroupConfig {
    pub name: String,
    #[serde(default)]
    pub shortcut: String,
    #[serde(default)]
    pub windows: Vec<WindowGroupWindow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub bar_height: i32,
    pub split_ratio_x: i32,
    pub split_ratio_y: i32,
    pub exclude_titles: Vec<String>,
    pub exclude_processes: Vec<String>,
    pub window_x: i32,
    pub window_y: i32,
    pub window_bg_rgba: [u8; 4],
    pub button_fg_rgb: [u8; 3],
    pub button_bg_rgb: [u8; 3],
    pub button_highlight_fg_rgb: [u8; 3],
    pub button_highlight_bg_rgb: [u8; 3],
    pub flip_main: bool,
    /// Draw the OS drop shadow around tile_wm's own windows (default: false).
    pub window_shadow: bool,
    pub min_window_height: i32,
    pub top_spacing: i32,
    pub bottom_spacing: i32,
    pub left_spacing: i32,
    pub right_spacing: i32,
    pub inner_spacing: i32,
    pub stack_enabled: bool,
    pub stack_bar_height: i32,
    pub stack_bar_bg_rgba: [u8; 4],
    pub stack_tab_fg_rgb: [u8; 3],
    #[serde(deserialize_with = "deserialize_rgba")]
    pub stack_tab_bg_rgba: [u8; 4],
    pub stack_tab_active_fg_rgb: [u8; 3],
    pub stack_tab_active_bg_rgb: [u8; 3],
    pub stack_tab_active_accent_rgb: [u8; 3],
    pub stack_tab_active_accent_position: String,
    pub stack_tab_max_width: i32,
    pub stack_tab_font_size: i32,
    pub tile_layouts: Vec<String>,
    pub apps: Vec<AppConfig>,
    #[serde(default)]
    pub window_groups: Vec<WindowGroupConfig>,
}

impl Config {
    /// Returns the customizable tiling button layout IDs, preserving the configured count
    /// (including 0, 1, 2, 4, 5, ...) while replacing any invalid or empty entry with a
    /// canonical fallback layout ID.
    pub fn normalized_tile_layouts(&self) -> Vec<String> {
        let fallbacks = crate::tiling::FALLBACK_TILE_LAYOUTS;
        self.tile_layouts
            .iter()
            .enumerate()
            .map(|(i, id)| {
                crate::tiling::TilingMode::from_layout_id(id)
                    .map(|m| m.as_str().to_string())
                    .unwrap_or_else(|| fallbacks[i % fallbacks.len()].to_string())
            })
            .collect()
    }

    /// Returns the normalized accent line position for active stack tabs (`"bottom"` or `"top"`).
    /// Defaults to `"bottom"` for empty or unrecognized values.
    pub fn normalized_stack_tab_active_accent_position(&self) -> &'static str {
        if self
            .stack_tab_active_accent_position
            .trim()
            .eq_ignore_ascii_case("top")
        {
            "top"
        } else {
            "bottom"
        }
    }

    /// Returns exclude_titles with "PopupHost" always included.
    /// Even if the user's config.toml does not contain "PopupHost", it will be
    /// treated as excluded at runtime.
    pub fn effective_exclude_titles(&self) -> Vec<String> {
        let mut titles = self.exclude_titles.clone();
        if !titles.iter().any(|t| t == "PopupHost") {
            titles.push("PopupHost".to_string());
        }
        titles
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bar_height: 40,
            split_ratio_x: 50,
            split_ratio_y: 50,
            exclude_titles: vec![],
            exclude_processes: vec!["tile_wm.exe".to_string()],
            window_x: 12,
            window_y: 7,
            window_bg_rgba: [11, 11, 11, 88],
            button_fg_rgb: [136, 136, 136],
            button_bg_rgb: [32, 32, 32],
            button_highlight_fg_rgb: [255, 255, 255],
            button_highlight_bg_rgb: [53, 155, 234],
            flip_main: false,
            window_shadow: false,
            min_window_height: 220,
            top_spacing: 55,
            bottom_spacing: 10,
            left_spacing: 10,
            right_spacing: 10,
            inner_spacing: 10,
            stack_enabled: true,
            stack_bar_height: 28,
            stack_bar_bg_rgba: [11, 11, 11, 11],
            stack_tab_fg_rgb: [160, 160, 160],
            stack_tab_bg_rgba: [32, 32, 32, 128],
            stack_tab_active_fg_rgb: [255, 255, 255],
            stack_tab_active_bg_rgb: [32, 32, 32],
            stack_tab_active_accent_rgb: [128, 212, 178],
            stack_tab_active_accent_position: "bottom".to_string(),
            stack_tab_max_width: 240,
            stack_tab_font_size: 12,
            tile_layouts: crate::tiling::DEFAULT_TILE_LAYOUTS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            apps: vec![],
            window_groups: vec![],
        }
    }
}

pub fn config_path() -> PathBuf {
    let local_app_data = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| {
        let home = std::env::var("USERPROFILE").unwrap_or_else(|_| r"C:\Users\Default".to_string());
        PathBuf::from(home)
            .join("AppData")
            .join("Local")
            .to_string_lossy()
            .into_owned()
    });
    let dir = PathBuf::from(local_app_data).join("tile_wm");
    fs::create_dir_all(&dir).ok();
    dir.join("config.toml")
}

fn deserialize_rgba<'de, D>(deserializer: D) -> Result<[u8; 4], D::Error>
where
    D: serde::Deserializer<'de>,
{
    let v = Vec::<u8>::deserialize(deserializer)?;
    match v.len() {
        4 => Ok([v[0], v[1], v[2], v[3]]),
        3 => Ok([v[0], v[1], v[2], 255]),
        len => Err(serde::de::Error::invalid_length(
            len,
            &"an array of 3 or 4 u8 color components",
        )),
    }
}

pub fn parse_config(content: &str) -> Result<Config, toml::de::Error> {
    let mut cfg: Config = toml::from_str(content)?;

    #[derive(Deserialize)]
    struct LegacyStackTabBg {
        stack_tab_bg_rgb: Option<[u8; 3]>,
        stack_tab_bg_rgba: Option<toml::Value>,
    }

    if let Ok(legacy) = toml::from_str::<LegacyStackTabBg>(content) {
        if legacy.stack_tab_bg_rgba.is_none() {
            if let Some([r, g, b]) = legacy.stack_tab_bg_rgb {
                cfg.stack_tab_bg_rgba = [r, g, b, 255];
            }
        }
    }

    Ok(cfg)
}

pub fn load_config() -> Config {
    let path = config_path();
    if path.exists() {
        let content = fs::read_to_string(&path).unwrap_or_default();
        parse_config(&content).unwrap_or_default()
    } else {
        let cfg = Config::default();
        save_config(&cfg);
        cfg
    }
}

pub fn save_config(config: &Config) {
    let path = config_path();
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let updated = render_config_preserving_comments(&existing, config);
    fs::write(&path, updated).ok();
}

/// Update an existing TOML string with values from `config` using `toml_edit`,
/// preserving existing comments, blank lines, key ordering, and formatting.
pub fn render_config_preserving_comments(existing: &str, config: &Config) -> String {
    let mut doc = existing
        .parse::<Document>()
        .unwrap_or_else(|_| Document::new());

    let root = doc.as_table_mut();

    set_i64(root, "bar_height", config.bar_height as i64);
    set_i64(root, "split_ratio_x", config.split_ratio_x as i64);
    set_i64(root, "split_ratio_y", config.split_ratio_y as i64);
    set_str_array(root, "exclude_titles", &config.exclude_titles);
    set_str_array(root, "exclude_processes", &config.exclude_processes);
    set_i64(root, "window_x", config.window_x as i64);
    set_i64(root, "window_y", config.window_y as i64);
    set_u8_array(root, "window_bg_rgba", &config.window_bg_rgba);
    set_u8_array(root, "button_fg_rgb", &config.button_fg_rgb);
    set_u8_array(root, "button_bg_rgb", &config.button_bg_rgb);
    set_u8_array(
        root,
        "button_highlight_fg_rgb",
        &config.button_highlight_fg_rgb,
    );
    set_u8_array(
        root,
        "button_highlight_bg_rgb",
        &config.button_highlight_bg_rgb,
    );
    set_bool(root, "flip_main", config.flip_main);
    set_bool(root, "window_shadow", config.window_shadow);
    set_i64(root, "min_window_height", config.min_window_height as i64);
    set_i64(root, "top_spacing", config.top_spacing as i64);
    set_i64(root, "bottom_spacing", config.bottom_spacing as i64);
    set_i64(root, "left_spacing", config.left_spacing as i64);
    set_i64(root, "right_spacing", config.right_spacing as i64);
    set_i64(root, "inner_spacing", config.inner_spacing as i64);
    set_bool(root, "stack_enabled", config.stack_enabled);
    set_i64(root, "stack_bar_height", config.stack_bar_height as i64);
    set_u8_array(root, "stack_bar_bg_rgba", &config.stack_bar_bg_rgba);
    set_u8_array(root, "stack_tab_fg_rgb", &config.stack_tab_fg_rgb);
    set_u8_array(root, "stack_tab_bg_rgba", &config.stack_tab_bg_rgba);
    root.remove("stack_tab_bg_rgb");
    set_u8_array(
        root,
        "stack_tab_active_fg_rgb",
        &config.stack_tab_active_fg_rgb,
    );
    set_u8_array(
        root,
        "stack_tab_active_bg_rgb",
        &config.stack_tab_active_bg_rgb,
    );
    set_u8_array(
        root,
        "stack_tab_active_accent_rgb",
        &config.stack_tab_active_accent_rgb,
    );
    set_str(
        root,
        "stack_tab_active_accent_position",
        config.normalized_stack_tab_active_accent_position(),
    );
    set_i64(
        root,
        "stack_tab_max_width",
        config.stack_tab_max_width as i64,
    );
    set_i64(
        root,
        "stack_tab_font_size",
        config.stack_tab_font_size as i64,
    );
    let normalized_layouts = config.normalized_tile_layouts();
    set_str_array(root, "tile_layouts", &normalized_layouts);

    set_apps(&mut doc, &config.apps);
    set_window_groups(&mut doc, &config.window_groups);

    doc.to_string()
}

fn replace_value_preserving_decor(existing: &mut Value, mut new_val: Value) {
    let decor = existing.decor().clone();
    *new_val.decor_mut() = decor;
    *existing = new_val;
}

fn set_i64(table: &mut Table, key: &str, val: i64) {
    if let Some(Item::Value(existing)) = table.get_mut(key) {
        if existing.as_integer() == Some(val) {
            return;
        }
        replace_value_preserving_decor(existing, Value::from(val));
    } else {
        table.insert(key, toml_edit::value(val));
    }
}

fn set_bool(table: &mut Table, key: &str, val: bool) {
    if let Some(Item::Value(existing)) = table.get_mut(key) {
        if existing.as_bool() == Some(val) {
            return;
        }
        replace_value_preserving_decor(existing, Value::from(val));
    } else {
        table.insert(key, toml_edit::value(val));
    }
}

fn set_str(table: &mut Table, key: &str, val: &str) {
    if let Some(Item::Value(existing)) = table.get_mut(key) {
        if existing.as_str() == Some(val) {
            return;
        }
        replace_value_preserving_decor(existing, Value::from(val));
    } else {
        table.insert(key, toml_edit::value(val));
    }
}

fn set_u8_array(table: &mut Table, key: &str, vals: &[u8]) {
    if let Some(Item::Value(existing)) = table.get_mut(key) {
        if let Some(arr) = existing.as_array() {
            let matches = arr.len() == vals.len()
                && arr
                    .iter()
                    .zip(vals.iter())
                    .all(|(v, &expected)| v.as_integer() == Some(expected as i64));
            if matches {
                return;
            }
        }
        let mut arr = Array::new();
        for &v in vals {
            arr.push(v as i64);
        }
        replace_value_preserving_decor(existing, Value::Array(arr));
    } else {
        let mut arr = Array::new();
        for &v in vals {
            arr.push(v as i64);
        }
        table.insert(key, toml_edit::value(arr));
    }
}

fn set_str_array(table: &mut Table, key: &str, vals: &[String]) {
    if let Some(Item::Value(existing)) = table.get_mut(key) {
        if let Some(arr) = existing.as_array() {
            let matches = arr.len() == vals.len()
                && arr
                    .iter()
                    .zip(vals.iter())
                    .all(|(v, expected)| v.as_str() == Some(expected.as_str()));
            if matches {
                return;
            }
        }
        let mut arr = Array::new();
        for s in vals {
            arr.push(s.as_str());
        }
        replace_value_preserving_decor(existing, Value::Array(arr));
    } else {
        let mut arr = Array::new();
        for s in vals {
            arr.push(s.as_str());
        }
        table.insert(key, toml_edit::value(arr));
    }
}

fn parse_existing_apps(doc: &Document) -> Option<Vec<AppConfig>> {
    #[derive(Deserialize)]
    struct AppsOnly {
        #[serde(default)]
        apps: Vec<AppConfig>,
    }
    toml::from_str::<AppsOnly>(&doc.to_string())
        .ok()
        .map(|a| a.apps)
}

fn app_to_table(app: &AppConfig) -> Table {
    let mut t = Table::new();
    t.insert("path", toml_edit::value(app.path.as_str()));
    let mut args_arr = Array::new();
    for a in &app.args {
        args_arr.push(a.as_str());
    }
    t.insert("args", toml_edit::value(args_arr));
    if let Some(ref wd) = app.work_dir {
        t.insert("work_dir", toml_edit::value(wd.as_str()));
    }
    if !app.children.is_empty() {
        let mut children_aot = ArrayOfTables::new();
        for child in &app.children {
            children_aot.push(app_to_table(child));
        }
        t.insert("children", Item::ArrayOfTables(children_aot));
    }
    t
}

fn set_apps(doc: &mut Document, apps: &[AppConfig]) {
    if let Some(existing_apps) = parse_existing_apps(doc) {
        if existing_apps == apps {
            return;
        }
    }

    if apps.is_empty() {
        doc.as_table_mut()
            .insert("apps", toml_edit::value(Array::new()));
        return;
    }

    // Preserve any leading comment above the first [[apps]] header
    let first_prefix = doc
        .get("apps")
        .and_then(|item| item.as_array_of_tables())
        .and_then(|aot| aot.get(0))
        .and_then(|t| {
            t.decor()
                .prefix()
                .and_then(|p| p.as_str())
                .map(|s| s.to_string())
        });

    let mut aot = ArrayOfTables::new();
    for (idx, app) in apps.iter().enumerate() {
        let mut t = app_to_table(app);
        if idx == 0 {
            if let Some(ref prefix) = first_prefix {
                t.decor_mut().set_prefix(prefix.clone());
            }
        }
        aot.push(t);
    }
    doc.as_table_mut().insert("apps", Item::ArrayOfTables(aot));
}

fn parse_existing_window_groups(doc: &Document) -> Option<Vec<WindowGroupConfig>> {
    #[derive(Deserialize)]
    struct GroupsOnly {
        #[serde(default)]
        window_groups: Vec<WindowGroupConfig>,
    }
    toml::from_str::<GroupsOnly>(&doc.to_string())
        .ok()
        .map(|g| g.window_groups)
}

fn window_group_window_to_table(w: &WindowGroupWindow) -> Table {
    let mut t = Table::new();
    t.insert("path", toml_edit::value(w.path.as_str()));
    let mut args_arr = Array::new();
    for a in &w.args {
        args_arr.push(a.as_str());
    }
    t.insert("args", toml_edit::value(args_arr));
    if let Some(ref wd) = w.work_dir {
        if !wd.is_empty() {
            t.insert("work_dir", toml_edit::value(wd.as_str()));
        }
    }
    t.insert("x", toml_edit::value(w.x as i64));
    t.insert("y", toml_edit::value(w.y as i64));
    t.insert("width", toml_edit::value(w.width as i64));
    t.insert("height", toml_edit::value(w.height as i64));
    t
}

fn window_group_to_table(group: &WindowGroupConfig) -> Table {
    let mut t = Table::new();
    t.insert("name", toml_edit::value(group.name.as_str()));
    if !group.shortcut.is_empty() {
        t.insert("shortcut", toml_edit::value(group.shortcut.as_str()));
    }
    if !group.windows.is_empty() {
        let mut wins_aot = ArrayOfTables::new();
        for w in &group.windows {
            wins_aot.push(window_group_window_to_table(w));
        }
        t.insert("windows", Item::ArrayOfTables(wins_aot));
    } else {
        t.insert("windows", toml_edit::value(Array::new()));
    }
    t
}

fn set_window_groups(doc: &mut Document, groups: &[WindowGroupConfig]) {
    if let Some(existing_groups) = parse_existing_window_groups(doc) {
        if existing_groups == groups {
            return;
        }
    }

    if groups.is_empty() {
        doc.as_table_mut().remove("window_groups");
        return;
    }

    let first_prefix = doc
        .get("window_groups")
        .and_then(|item| item.as_array_of_tables())
        .and_then(|aot| aot.get(0))
        .and_then(|t| {
            t.decor()
                .prefix()
                .and_then(|p| p.as_str())
                .map(|s| s.to_string())
        });

    let mut aot = ArrayOfTables::new();
    for (idx, group) in groups.iter().enumerate() {
        let mut t = window_group_to_table(group);
        if idx == 0 {
            if let Some(ref prefix) = first_prefix {
                t.decor_mut().set_prefix(prefix.clone());
            } else {
                t.decor_mut().set_prefix("\n");
            }
        }
        aot.push(t);
    }
    doc.as_table_mut()
        .insert("window_groups", Item::ArrayOfTables(aot));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_comments_and_inline_comments_on_update() {
        let input = r#"# Top comment
bar_height = 36
window_x = 100 # inline x comment
window_y = 200
# flip comment
flip_main = false # inline flip comment

# ─── Stack Window / Tab-Bar 設定 ───
# tab-bar の高さ
stack_bar_height = 28
stack_bar_bg_rgba = [
    11,
    11,
    11,
    11,
]

# Apps section comment
[[apps]]
path = 'C:\Windows\explorer.exe'
args = []
"#;

        let mut cfg: Config = toml::from_str(input).expect("parse initial");
        cfg.window_x = 2130;
        cfg.flip_main = true;

        let out = render_config_preserving_comments(input, &cfg);

        assert!(out.contains("# Top comment"));
        assert!(out.contains("window_x = 2130 # inline x comment"));
        assert!(out.contains("# flip comment"));
        assert!(out.contains("flip_main = true # inline flip comment"));
        assert!(out.contains("# ─── Stack Window / Tab-Bar 設定 ───"));
        assert!(out.contains("# tab-bar の高さ"));
        assert!(out.contains("# Apps section comment"));

        // Verify the resulting TOML parses back identically to cfg
        let reparsed: Config = toml::from_str(&out).expect("reparse updated");
        assert_eq!(reparsed.window_x, 2130);
        assert!(reparsed.flip_main);
        assert_eq!(reparsed.stack_bar_height, 28);
        assert_eq!(reparsed.stack_tab_active_accent_rgb, [128, 212, 178]);
        assert_eq!(reparsed.stack_tab_active_accent_position, "bottom");
        assert_eq!(reparsed.apps.len(), 1);
        assert_eq!(reparsed.apps[0].path, r"C:\Windows\explorer.exe");
    }

    #[test]
    fn new_keys_inserted_before_apps_table() {
        let input = r#"bar_height = 36

# My apps
[[apps]]
path = 'C:\Windows\notepad.exe'
args = []
"#;

        let mut cfg: Config = toml::from_str(input).expect("parse initial");
        cfg.stack_bar_height = 32;

        let out = render_config_preserving_comments(input, &cfg);
        assert!(out.contains("# My apps"));

        let reparsed: Config = toml::from_str(&out).expect("reparse with new keys");
        assert_eq!(reparsed.stack_bar_height, 32);
        assert_eq!(reparsed.apps.len(), 1);
        assert_eq!(reparsed.apps[0].path, r"C:\Windows\notepad.exe");
    }

    #[test]
    fn apps_with_folder_children_round_trip() {
        let input = "# Header\nbar_height = 36\n";
        let mut cfg: Config = toml::from_str(input).expect("parse");
        cfg.apps = vec![
            AppConfig {
                path: r"C:\Windows\explorer.exe".into(),
                args: vec![],
                work_dir: None,
                children: vec![],
            },
            AppConfig {
                path: String::new(),
                args: vec![],
                work_dir: None,
                children: vec![
                    AppConfig {
                        path: r"C:\a.exe".into(),
                        args: vec!["--flag".into()],
                        work_dir: Some(r"C:\".into()),
                        children: vec![],
                    },
                    AppConfig {
                        path: r"C:\b.exe".into(),
                        args: vec![],
                        work_dir: None,
                        children: vec![],
                    },
                ],
            },
        ];

        let out = render_config_preserving_comments(input, &cfg);
        assert!(out.contains("# Header"));
        let reparsed: Config = toml::from_str(&out).expect("reparse folder apps");
        assert_eq!(reparsed.apps, cfg.apps);
    }

    #[test]
    fn tile_layouts_round_trip_and_normalization() {
        // Omitted key -> defaults to 3 buttons
        let input = "# Header\nbar_height = 36\n";
        let mut cfg: Config = toml::from_str(input).expect("parse");
        assert_eq!(
            cfg.normalized_tile_layouts(),
            vec![
                "lr_left".to_string(),
                "lr_split_r_main_l".to_string(),
                "grid4_tl".to_string()
            ]
        );

        // Custom count (5 buttons) with an invalid entry -> preserves count & normalizes invalid
        cfg.tile_layouts = vec![
            "tb_top".into(),
            "col3_split_cr".into(),
            "invalid_layout".into(),
            "col3_split_lr".into(),
            "".into(),
        ];
        assert_eq!(
            cfg.normalized_tile_layouts(),
            vec![
                "tb_top".to_string(),
                "col3_split_cr".to_string(),
                "grid4_tl".to_string(),
                "col3_split_lr".to_string(),
                "col3_split_c".to_string(),
            ]
        );

        let out = render_config_preserving_comments(input, &cfg);
        let reparsed: Config = toml::from_str(&out).expect("reparse");
        assert_eq!(
            reparsed.normalized_tile_layouts(),
            vec![
                "tb_top".to_string(),
                "col3_split_cr".to_string(),
                "grid4_tl".to_string(),
                "col3_split_lr".to_string(),
                "col3_split_c".to_string(),
            ]
        );

        // Explicit empty array -> 0 tiling buttons (Float only)
        let empty_input = "bar_height = 36\ntile_layouts = []\n";
        let empty_cfg: Config = toml::from_str(empty_input).expect("parse empty");
        assert!(empty_cfg.normalized_tile_layouts().is_empty());
        let empty_out = render_config_preserving_comments(empty_input, &empty_cfg);
        let empty_reparsed: Config = toml::from_str(&empty_out).expect("reparse empty");
        assert!(empty_reparsed.normalized_tile_layouts().is_empty());
    }

    #[test]
    fn window_groups_round_trip_and_preserves_comments() {
        let input = r#"# Header comment
bar_height = 36

# My apps
[[apps]]
path = 'C:\Windows\notepad.exe'
args = []
"#;
        let mut cfg: Config = toml::from_str(input).expect("parse initial");
        assert!(cfg.window_groups.is_empty());

        cfg.window_groups = vec![WindowGroupConfig {
            name: "Dev".into(),
            shortcut: "1".into(),
            windows: vec![
                WindowGroupWindow {
                    path: r"C:\Windows\notepad.exe".into(),
                    args: vec!["--flag".into(), r"C:\notes\todo.txt".into()],
                    work_dir: Some(r"C:\notes".into()),
                    x: 10,
                    y: 40,
                    width: 900,
                    height: 800,
                },
                WindowGroupWindow {
                    path: r"C:\Windows\explorer.exe".into(),
                    args: vec![r"H:\prj\tile_wm".into()],
                    work_dir: None,
                    x: 920,
                    y: 40,
                    width: 800,
                    height: 800,
                },
            ],
        }];

        let out = render_config_preserving_comments(input, &cfg);
        assert!(out.contains("# Header comment"));
        assert!(out.contains("# My apps"));
        assert!(out.contains("[[window_groups]]"));
        assert!(out.contains("[[window_groups.windows]]"));

        let reparsed: Config = toml::from_str(&out).expect("reparse window_groups");
        assert_eq!(reparsed.window_groups, cfg.window_groups);
        assert_eq!(reparsed.apps.len(), 1);

        // Removing all window_groups cleanly removes [[window_groups]] while preserving comments & apps
        cfg.window_groups.clear();
        let removed_out = render_config_preserving_comments(&out, &cfg);
        assert!(removed_out.contains("# Header comment"));
        assert!(removed_out.contains("# My apps"));
        assert!(!removed_out.contains("[[window_groups]]"));
        let removed_reparsed: Config = toml::from_str(&removed_out).expect("reparse after delete");
        assert!(removed_reparsed.window_groups.is_empty());
        assert_eq!(removed_reparsed.apps.len(), 1);
    }

    #[test]
    fn stack_tab_active_accent_position_defaults_to_bottom_and_normalizes() {
        let default_cfg = Config::default();
        assert_eq!(default_cfg.stack_tab_active_accent_position, "bottom");
        assert_eq!(
            default_cfg.normalized_stack_tab_active_accent_position(),
            "bottom"
        );

        let top_cfg: Config =
            toml::from_str("stack_tab_active_accent_position = \"TOP\"\n").expect("parse top");
        assert_eq!(top_cfg.normalized_stack_tab_active_accent_position(), "top");

        let top_out = render_config_preserving_comments("# Accent comment\n", &top_cfg);
        assert!(top_out.contains("stack_tab_active_accent_position = \"top\""));
        let reparsed_top: Config = toml::from_str(&top_out).expect("reparse top");
        assert_eq!(reparsed_top.stack_tab_active_accent_position, "top");

        let invalid_cfg: Config =
            toml::from_str("stack_tab_active_accent_position = \"left\"\n").expect("parse invalid");
        assert_eq!(
            invalid_cfg.normalized_stack_tab_active_accent_position(),
            "bottom"
        );
    }

    #[test]
    fn stack_tab_bg_rgba_supports_transparency_and_legacy_rgb_fallback() {
        let default_cfg = Config::default();
        assert_eq!(default_cfg.stack_tab_bg_rgba, [32, 32, 32, 128]);

        let rgba_toml = "stack_tab_bg_rgba = [10, 20, 30, 0]\n";
        let rgba_cfg = parse_config(rgba_toml).expect("parse rgba");
        assert_eq!(rgba_cfg.stack_tab_bg_rgba, [10, 20, 30, 0]);

        let rendered = render_config_preserving_comments(rgba_toml, &rgba_cfg);
        assert!(rendered.contains("stack_tab_bg_rgba = [10, 20, 30, 0]"));

        // 3-element stack_tab_bg_rgba defaults alpha to 255
        let rgb3_cfg = parse_config("stack_tab_bg_rgba = [10, 20, 30]\n").expect("parse 3-elem");
        assert_eq!(rgb3_cfg.stack_tab_bg_rgba, [10, 20, 30, 255]);

        // Legacy stack_tab_bg_rgb falls back cleanly when stack_tab_bg_rgba is absent
        let legacy_toml = "stack_tab_bg_rgb = [40, 50, 60]\n";
        let legacy_cfg = parse_config(legacy_toml).expect("parse legacy");
        assert_eq!(legacy_cfg.stack_tab_bg_rgba, [40, 50, 60, 255]);

        let migrated = render_config_preserving_comments(legacy_toml, &legacy_cfg);
        assert!(migrated.contains("stack_tab_bg_rgba = [40, 50, 60, 255]"));
        assert!(!migrated.contains("stack_tab_bg_rgb ="));

        // When both keys exist, stack_tab_bg_rgba wins
        let both_toml = "stack_tab_bg_rgb = [1, 2, 3]\nstack_tab_bg_rgba = [11, 22, 33, 64]\n";
        let both_cfg = parse_config(both_toml).expect("parse both");
        assert_eq!(both_cfg.stack_tab_bg_rgba, [11, 22, 33, 64]);
    }
}
