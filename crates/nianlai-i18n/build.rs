//! 从 i18n/zh-CN.json 生成键名常量：`tray.open` → `TRAY_OPEN`。复数形式只生成一个基础键。

use std::{collections::BTreeMap, env, fs, path::Path};

fn main() {
    let directory = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../i18n");
    println!("cargo:rerun-if-changed={}", directory.display());
    let text = fs::read_to_string(directory.join("zh-CN.json")).expect("读不到 i18n/zh-CN.json");
    let catalog: BTreeMap<String, String> =
        serde_json::from_str(&text).expect("i18n/zh-CN.json 应是扁平的字符串表");
    let mut constants = BTreeMap::new();
    for key in catalog.keys() {
        let base = ["_one", "_few", "_many", "_other"]
            .iter()
            .find_map(|form| key.strip_suffix(form))
            .unwrap_or(key);
        let name = base.replace('.', "_").to_uppercase();
        if let Some(other) = constants.insert(name.clone(), base) {
            assert_eq!(other, base, "两个键生成了同一个常量 {name}");
        }
    }
    let code: String = constants
        .iter()
        .map(|(name, key)| format!("pub const {name}: &str = {key:?};\n"))
        .collect();
    fs::write(
        Path::new(&env::var("OUT_DIR").unwrap()).join("i18n_keys.rs"),
        code,
    )
    .unwrap();
}
