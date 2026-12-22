//! 粘贴前的文字处理：“去换行粘贴”、编辑框里的按钮和粘贴时自动去首尾空白都在这里。
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Transform {
    /// 去换行：各行去掉首尾空白后接成一行。
    Flat,
    /// 去首尾空格和空行。
    Trim,
    Upper,
    Lower,
}

impl Transform {
    pub fn apply(self, text: &str) -> String {
        match self {
            Self::Flat => flat(text),
            Self::Trim => text.trim().to_owned(),
            Self::Upper => text.to_uppercase(),
            Self::Lower => text.to_lowercase(),
        }
    }
}

/// 粘贴时自动去掉首尾的空格和换行。几行都有缩进时（多半是代码）保留第一行的缩进，免得错位；
/// 只有空白的内容原样返回，用户就是想贴空白。
pub fn trim_edges(text: &str) -> &str {
    let body = text.trim_start();
    if body.is_empty() {
        return text;
    }
    let start = text.len() - body.len();
    let mut rest = body
        .lines()
        .skip(1)
        .filter(|line| !line.trim().is_empty())
        .peekable();
    let indented = rest.peek().is_some() && rest.all(|line| line.starts_with(char::is_whitespace));
    let start = if indented {
        text[..start].rfind('\n').map_or(0, |at| at + 1)
    } else {
        start
    };
    text[start..].trim_end()
}

// 中日文之间直接相连，其余用一个空格隔开；空行不留痕迹。
fn flat(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if let (Some(before), Some(after)) = (output.chars().next_back(), line.chars().next())
            && !(wide(before) && wide(after))
        {
            output.push(' ');
        }
        output.push_str(line);
    }
    output
}

// 汉字、假名和全角标点：相邻时中间不需要空格。
fn wide(character: char) -> bool {
    matches!(character,
        '\u{2E80}'..='\u{30FF}' | '\u{31C0}'..='\u{31FF}' | '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}' | '\u{FE30}'..='\u{FE4F}' | '\u{FF00}'..='\u{FFEF}' | '\u{20000}'..='\u{3FFFF}'
        | '“' | '”' | '‘' | '’' | '…' | '—')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_are_trimmed_but_shared_indentation_and_blank_text_stay() {
        for (text, expected) in [
            ("  你好 \r\n", "你好"),
            ("\u{3000}\n 第一段\n第二段\n\n", "第一段\n第二段"),
            ("\r\n    if a:\r\n        b\r\n", "    if a:\r\n        b"),
            ("cargo test\n", "cargo test"),
            (" \n ", " \n "),
            ("", ""),
            ("原样", "原样"),
        ] {
            assert_eq!(trim_edges(text), expected, "{text:?}");
        }
    }

    #[test]
    fn transforms_follow_the_labels() {
        assert_eq!(
            Transform::Flat.apply("  第一行，\r\n第二行\r\n\r\nthe next\nline  \n"),
            "第一行，第二行 the next line"
        );
        assert_eq!(Transform::Flat.apply("一行"), "一行");
        assert_eq!(Transform::Trim.apply("\r\n  a\r\n  b \n"), "a\r\n  b");
        assert_eq!(Transform::Upper.apply("abc 中文é"), "ABC 中文É");
        assert_eq!(Transform::Lower.apply("ABC 中文"), "abc 中文");
    }
}
