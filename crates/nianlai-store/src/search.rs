use crate::*;
use rusqlite::params_from_iter;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchMode {
    Recent,
    Index,
    Substring,
    Mixed,
}
/// Time bounds use the same sort timestamp as the panel, inclusive start and exclusive end.
#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct SearchFilter {
    pub source: Option<String>,
    pub kind: Option<String>,
    pub since_ms: Option<i64>,
    pub before_ms: Option<i64>,
    /// 翻页：只取排在这一条（sort_ms, sort_order）之后、更早的内容；面板滚到底时带上已显示的最后一条。
    #[serde(default)]
    pub after: Option<(i64, i64)>,
}

#[derive(Serialize)]
pub struct Search {
    pub has_more: bool,
    pub items: Vec<Metadata>,
    pub words: usize,
    pub characters: usize,
    pub mode: SearchMode,
    pub elapsed_ms: f64,
}
pub fn search(c: &Connection, query: &str, filter: SearchFilter) -> Result<Search> {
    let started = Instant::now();
    let words: Vec<_> = query.split_whitespace().collect();
    let indexed = words.iter().filter(|w| w.chars().count() >= 3).count();
    let short = words.len() - indexed;
    let mode = match (indexed == 0, short == 0) {
        (true, true) => SearchMode::Recent,
        (false, true) => SearchMode::Index,
        (true, false) => SearchMode::Substring,
        (false, false) => SearchMode::Mixed,
    };
    // 常见词可能命中半个库；沿排序索引取满一页（300 条）即停止，避免先搬出全部预览再排序。
    // favorites / source_apps 都是主键点查 JOIN，不影响排序索引驱动 contents。
    let mut sql = format!(
        "SELECT {} FROM contents c INDEXED BY content_order LEFT JOIN favorites fv ON fv.content_id=c.id LEFT JOIN source_apps sa ON sa.id=c.source_app_id",
        schema::COLUMNS
    );
    let mut predicates = vec![schema::LIVE.to_owned()];
    let mut params = Vec::new();
    if let Some(source) = filter.source.filter(|s| !s.is_empty()) {
        predicates.push("c.source = ? COLLATE NOCASE".to_owned());
        params.push(source);
    }
    if let Some(kind) = filter.kind {
        predicates.push("c.kind = ?".to_owned());
        params.push(kind);
    }
    if let Some(start) = filter.since_ms {
        predicates.push("c.sort_ms >= CAST(? AS INTEGER)".to_owned());
        params.push(start.to_string());
    }
    if let Some(end) = filter.before_ms {
        predicates.push("c.sort_ms < CAST(? AS INTEGER)".to_owned());
        params.push(end.to_string());
    }
    if let Some((sort_ms, sort_order)) = filter.after {
        predicates
            .push("(c.sort_ms,c.sort_order) < (CAST(? AS INTEGER),CAST(? AS INTEGER))".to_owned());
        params.push(sort_ms.to_string());
        params.push(sort_order.to_string());
    }
    // 每个词各有一个谓词：命中正文，或命中收藏的标题 / 备注（C09）。
    // 标题 / 备注同样只折叠 ASCII 大小写；instr 不把 %、_ 和反斜杠当成通配符。
    const LABEL: &str = "c.id IN (SELECT content_id FROM favorites WHERE instr(lower(title||char(10)||note),?) > 0)";
    for word in &words {
        let folded = word.to_ascii_lowercase();
        if word.chars().count() >= 3 {
            predicates.push(format!(
                "(c.id IN (SELECT rowid FROM search_index WHERE search_index MATCH ?) OR {LABEL})"
            ));
            params.push(format!("\"{}\"", word.replace('"', "\"\"")));
        } else {
            predicates.push(format!("(instr(c.search_text,?) > 0 OR {LABEL})"));
            params.push(folded.clone());
        }
        params.push(folded);
    }
    sql.push_str(&format!(" WHERE {}", predicates.join(" AND ")));
    sql.push_str(&format!(
        " ORDER BY c.sort_ms DESC,c.sort_order DESC LIMIT {}",
        CACHE_LIMIT + 1
    ));
    let mut items = c
        .prepare_cached(&sql)?
        .query_map(params_from_iter(params), schema::metadata_row)?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let has_more = items.len() > CACHE_LIMIT;
    items.truncate(CACHE_LIMIT);
    Ok(Search {
        has_more,
        items,
        words: words.len(),
        characters: query.chars().count(),
        mode,
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
    })
}
