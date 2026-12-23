//! 多语言文案。文案在 `i18n/<语言>.json`，编译期嵌入，前端也用同一份。
//!
//! 代码里只写 `keys::TRAY_OPEN` 这样的常量（build.rs 从 zh-CN.json 生成），写错键名编译不过。
//! 当前语言是进程全局的：启动时按设置和系统语言定一次，设置里改语言时再定。
//! 新增语言：在 `LANGUAGES` 加一行、在 `from_tag` 和 `plural` 加映射、放一份 json；
//! 键、变量和复数形式是否齐全由下面的测试检查。日志不翻译。

use std::{
    collections::HashMap,
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

pub struct Language {
    /// BCP-47 标签，也是设置里存的值和文件名。
    pub tag: &'static str,
    /// 用这种语言写的自己的名字，设置里的下拉框用。
    pub name: &'static str,
    source: &'static str,
}

macro_rules! language {
    ($tag:literal, $name:literal) => {
        Language {
            tag: $tag,
            name: $name,
            source: include_str!(concat!("../../../i18n/", $tag, ".json")),
        }
    };
}

/// 第一个是源语言，第二个是认不出系统语言、缺翻译时用的英语。
pub const LANGUAGES: [Language; 11] = [
    language!("zh-CN", "简体中文"),
    language!("en-US", "English"),
    language!("zh-TW", "繁體中文"),
    language!("ja-JP", "日本語"),
    language!("ko-KR", "한국어"),
    language!("es-ES", "Español"),
    language!("fr-FR", "Français"),
    language!("de-DE", "Deutsch"),
    language!("pt-BR", "Português (Brasil)"),
    language!("ru-RU", "Русский"),
    language!("it-IT", "Italiano"),
];
const SOURCE: usize = 0;
const FALLBACK: usize = 1;

static CURRENT: AtomicUsize = AtomicUsize::new(SOURCE);

/// 当前语言的标签。
pub fn current() -> &'static str {
    LANGUAGES[CURRENT.load(Ordering::Relaxed)].tag
}

/// 按设置和系统的界面语言列表切换当前语言；返回是否变了。
pub fn apply(setting: &str, system: &[String]) -> bool {
    let next = resolve(setting, system);
    CURRENT.swap(next, Ordering::Relaxed) != next
}

/// 设置里的值是否认识（`auto` 或支持的语言）。
pub fn is_setting(value: &str) -> bool {
    value == "auto" || LANGUAGES.iter().any(|language| language.tag == value)
}

/// 设置里选了就用选的；`auto` 或不认识时按系统语言列表取第一个支持的，都不支持用英语。
fn resolve(setting: &str, system: &[String]) -> usize {
    std::iter::once(setting)
        .chain(system.iter().map(String::as_str))
        .find_map(from_tag)
        .unwrap_or(FALLBACK)
}

/// 地区变体归到支持的那一种：zh-HK → zh-TW，pt-PT → pt-BR，es-MX → es-ES。
fn from_tag(tag: &str) -> Option<usize> {
    let tag = tag.trim().to_ascii_lowercase();
    let mut parts = tag.split('-');
    let target = match parts.next()? {
        "zh" => {
            // 文字（Hans / Hant）优先于地区；单字母之后是扩展，不看。
            let parts: Vec<_> = parts.take_while(|part| part.len() > 1).collect();
            let traditional = if parts.contains(&"hans") {
                false
            } else {
                parts
                    .iter()
                    .any(|part| matches!(*part, "hant" | "tw" | "hk" | "mo"))
            };
            if traditional { "zh-TW" } else { "zh-CN" }
        }
        "en" => "en-US",
        "ja" => "ja-JP",
        "ko" => "ko-KR",
        "es" => "es-ES",
        "fr" => "fr-FR",
        "de" => "de-DE",
        "pt" => "pt-BR",
        "ru" => "ru-RU",
        "it" => "it-IT",
        _ => return None,
    };
    LANGUAGES.iter().position(|language| language.tag == target)
}

type Catalog = HashMap<String, String>;

fn catalog(language: usize) -> &'static Catalog {
    static CATALOGS: [OnceLock<Catalog>; LANGUAGES.len()] =
        [const { OnceLock::new() }; LANGUAGES.len()];
    CATALOGS[language].get_or_init(|| {
        let mut catalog: Catalog =
            serde_json::from_str(LANGUAGES[language].source).unwrap_or_default();
        let paste_key = paste_key(&catalog);
        for text in catalog.values_mut().filter(|text| text.contains(PASTE_KEY)) {
            *text = text.replace(PASTE_KEY, &paste_key);
        }
        catalog
    })
}

/// 文案里的粘贴键按平台和语言固定，加载时填好：Mac 是 ⌘V，德语键盘上是 Strg+V。
const PASTE_KEY: &str = "{paste_key}";
fn paste_key(catalog: &Catalog) -> String {
    if cfg!(target_os = "macos") {
        "⌘V".into()
    } else {
        format!(
            "{}+V",
            catalog.get("key.ctrl").map_or("Ctrl", String::as_str)
        )
    }
}

/// 取文案：当前语言 → 英语 → 简体中文 → 键名。
pub fn text(key: &'static str) -> &'static str {
    [CURRENT.load(Ordering::Relaxed), FALLBACK, SOURCE]
        .into_iter()
        .find_map(|language| catalog(language).get(key))
        .map_or(key, String::as_str)
}

/// 带变量的文案。有 `count` 时按当前语言的复数规则选 `_one` / `_few` / `_many` / `_other`，
/// 没有对应形式就用同一种语言的 `_other`，再没有才换语言。
pub fn format(key: &'static str, args: &[(&str, String)]) -> String {
    let count = args
        .iter()
        .find(|(name, _)| *name == "count")
        .and_then(|(_, value)| value.parse::<u64>().ok());
    let current = CURRENT.load(Ordering::Relaxed);
    let template = [current, FALLBACK, SOURCE]
        .into_iter()
        .find_map(|language| {
            let catalog = catalog(language);
            count
                .and_then(|count| {
                    let form = plural(LANGUAGES[language].tag, count);
                    catalog
                        .get(&format!("{key}_{form}"))
                        .or_else(|| catalog.get(&format!("{key}_other")))
                })
                .or_else(|| catalog.get(key))
        })
        .map_or(key, String::as_str);
    let mut result = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let Some(length) = rest[start..].find('}') else {
            break;
        };
        let name = &rest[start + 1..start + length];
        result.push_str(&rest[..start]);
        match args.iter().find(|(known, _)| *known == name) {
            Some((_, value)) => result.push_str(value),
            None => result.push_str(&rest[start..=start + length]),
        }
        rest = &rest[start + length + 1..];
    }
    result.push_str(rest);
    result
}

/// CLDR 的整数复数类别。
fn plural(tag: &str, count: u64) -> &'static str {
    match tag {
        "zh-CN" | "zh-TW" | "ja-JP" | "ko-KR" => "other",
        "fr-FR" | "pt-BR" if count < 2 => "one",
        "ru-RU" => match (count % 10, count % 100) {
            (1, tens) if tens != 11 => "one",
            (2..=4, tens) if !(12..=14).contains(&tens) => "few",
            _ => "many",
        },
        "fr-FR" | "pt-BR" => "other",
        _ if count == 1 => "one",
        _ => "other",
    }
}

/// 键名常量，由 build.rs 从 i18n/zh-CN.json 生成。
pub mod keys {
    include!(concat!(env!("OUT_DIR"), "/i18n_keys.rs"));
}

/// `t!(KEY)` 得到 `&'static str`；`t!(KEY, name = value, …)` 得到填好变量的 `String`。
#[macro_export]
macro_rules! t {
    ($key:ident) => {
        $crate::text($crate::keys::$key)
    };
    ($key:ident, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::format($crate::keys::$key, &[$((stringify!($name), $value.to_string())),+])
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    fn load(language: usize) -> BTreeMap<String, String> {
        serde_json::from_str(LANGUAGES[language].source).unwrap_or_else(|error| {
            panic!("{} 不是扁平的字符串表：{error}", LANGUAGES[language].tag)
        })
    }
    /// `a.b_one` → (`a.b`, Some("one"))
    fn split(key: &str) -> (&str, Option<&str>) {
        for form in ["one", "few", "many", "other"] {
            if let Some(base) = key.strip_suffix(form).and_then(|key| key.strip_suffix('_')) {
                return (base, Some(form));
            }
        }
        (key, None)
    }
    fn variables(text: &str) -> BTreeSet<String> {
        text.split('{')
            .skip(1)
            .map(|part| part.split_once('}').expect("花括号没有配对").0.to_owned())
            .collect()
    }
    /// 这种语言的整数会用到哪些复数形式。
    fn forms(tag: &str) -> BTreeSet<&'static str> {
        (0..200).map(|count| plural(tag, count)).collect()
    }

    #[test]
    fn every_language_has_the_same_keys_variables_and_all_plural_forms() {
        let source = load(SOURCE);
        let bases = |catalog: &BTreeMap<String, String>| -> BTreeSet<String> {
            catalog.keys().map(|key| split(key).0.to_owned()).collect()
        };
        for (language, Language { tag, .. }) in LANGUAGES.iter().enumerate() {
            let catalog = load(language);
            let missing: Vec<_> = bases(&source)
                .difference(&bases(&catalog))
                .cloned()
                .collect();
            let extra: Vec<_> = bases(&catalog)
                .difference(&bases(&source))
                .cloned()
                .collect();
            assert!(
                missing.is_empty() && extra.is_empty(),
                "{tag} 缺 {missing:?}，多 {extra:?}"
            );
            for (key, text) in &catalog {
                assert!(!text.trim().is_empty(), "{tag} 的 {key} 是空的");
                assert_eq!(
                    text.matches("**").count() % 2,
                    0,
                    "{tag} 的 {key} 加粗没有配对"
                );
                let (base, form) = split(key);
                let original = source
                    .get(base)
                    .or_else(|| source.get(&format!("{base}_other")));
                let mut expected = variables(original.expect("源语言有这个键"));
                let actual = variables(text);
                // “1 个”可以直接写成词，不一定带数字。
                if form == Some("one") && !actual.contains("count") {
                    expected.remove("count");
                }
                assert_eq!(actual, expected, "{tag} 的 {key} 变量不一致");
            }
            for base in source
                .keys()
                .filter(|key| split(key).1.is_some())
                .map(|key| split(key).0)
            {
                let has: BTreeSet<_> = forms(tag)
                    .into_iter()
                    .filter(|form| catalog.contains_key(&format!("{base}_{form}")))
                    .collect();
                assert_eq!(has, forms(tag), "{tag} 的 {base} 复数形式不齐");
            }
        }
    }

    #[test]
    fn system_languages_map_to_the_closest_supported_one() {
        let tag = |setting: &str, system: &[&str]| {
            let system: Vec<_> = system.iter().map(|tag| (*tag).to_owned()).collect();
            LANGUAGES[resolve(setting, &system)].tag
        };
        for chinese in ["zh", "zh-CN", "zh-Hans-HK", "zh-SG", "ZH-hans"] {
            assert_eq!(tag("auto", &[chinese]), "zh-CN", "{chinese}");
        }
        for traditional in ["zh-TW", "zh-HK", "zh-Hant", "zh-Hant-CN", "zh-MO"] {
            assert_eq!(tag("auto", &[traditional]), "zh-TW", "{traditional}");
        }
        for (system, expected) in [
            ("pt-PT", "pt-BR"),
            ("es-MX", "es-ES"),
            ("fr-CA", "fr-FR"),
            ("de-AT", "de-DE"),
            ("ja", "ja-JP"),
            ("ko-KR", "ko-KR"),
            ("ru", "ru-RU"),
            ("it-CH", "it-IT"),
        ] {
            assert_eq!(tag("auto", &[system]), expected, "{system}");
        }
        assert_eq!(tag("auto", &["en-GB", "zh-CN"]), "en-US");
        assert_eq!(
            tag("auto", &["ar-SA", "zh-CN"]),
            "zh-CN",
            "不支持的看下一个"
        );
        assert_eq!(tag("auto", &["ar-SA"]), "en-US");
        assert_eq!(tag("auto", &[]), "en-US");
        assert_eq!(tag("zh-CN", &["en-US"]), "zh-CN", "设置里选了就用选的");
        assert_eq!(
            tag("xx-YY", &["zh-CN"]),
            "zh-CN",
            "设置里的值不认识就跟随系统"
        );
    }

    #[test]
    fn plural_rules_cover_russian_and_french() {
        let russian = |count| plural("ru-RU", count);
        assert_eq!([1, 21, 101].map(russian), ["one"; 3]);
        assert_eq!([2, 4, 22].map(russian), ["few"; 3]);
        assert_eq!([0, 5, 11, 12, 14, 111, 112].map(russian), ["many"; 7]);
        assert_eq!(
            [0, 1, 2].map(|count| plural("fr-FR", count)),
            ["one", "one", "other"]
        );
        assert_eq!(
            [0, 1, 2].map(|count| plural("en-US", count)),
            ["other", "one", "other"]
        );
        assert_eq!(plural("ja-JP", 1), "other");
    }

    #[test]
    fn variables_are_filled_and_unknown_ones_are_kept() {
        assert_eq!(
            t!(TRAY_OPEN, hotkey = "Ctrl+`"),
            load(SOURCE)["tray.open"].replace("{hotkey}", "Ctrl+`")
        );
        assert!(format(keys::TRAY_OPEN, &[]).contains("{hotkey}"));
        let pasted = t!(PASTE_COPIED_PRESS);
        assert!(pasted.contains(if cfg!(target_os = "macos") {
            "⌘V"
        } else {
            "Ctrl+V"
        }));
        assert_eq!(text("not.a.key"), "not.a.key");
    }
}
