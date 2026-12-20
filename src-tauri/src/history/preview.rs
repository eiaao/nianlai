//! 完整预览（M2-7 / F04）：全文、图片。
//!
//! 列表里的预览只存前 300 个字；完整预览按需从库里取全文，先给前一段，滚到底再取其余。
//! 图片现场从原图解码、按需缩小成 PNG。列表和预览用的小图（长边不超过 `DISK_THUMB_MAX`）
//! 另外落盘缓存，下次直接读，不用再解码原图。
use super::{History, storage::base64, user_message};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// 小图落盘缓存：`<数据目录>\thumbs\<内容指纹>-<长边>.bin`，文件头 `NLT1` + 原图宽、高（u32 小端），
/// 后面是 PNG。内容指纹变了就是另一张图；内容不在了由每日清理收走（见 nianlai_store::collect_garbage）。
const THUMB_MAGIC: &[u8; 4] = b"NLT1";
const DISK_THUMB_MAX: u32 = 480;

fn read_thumb(path: &Path, bytes: usize) -> Option<ImageView> {
    let file = fs::read(path).ok()?;
    if file.get(..4)? != THUMB_MAGIC {
        return None;
    }
    let width = u32::from_le_bytes(file.get(4..8)?.try_into().ok()?);
    let height = u32::from_le_bytes(file.get(8..12)?.try_into().ok()?);
    let png = file.get(12..).filter(|png| png.starts_with(b"\x89PNG"))?;
    Some(ImageView {
        url: format!("data:image/png;base64,{}", base64(png)),
        width,
        height,
        bytes,
    })
}

/// 尽力而为：写不进去下次再现场解码，不影响这次显示。
fn write_thumb(path: &Path, png: &[u8], width: u32, height: u32) {
    let Some(folder) = path.parent() else {
        return;
    };
    let mut file = Vec::with_capacity(12 + png.len());
    file.extend_from_slice(THUMB_MAGIC);
    file.extend_from_slice(&width.to_le_bytes());
    file.extend_from_slice(&height.to_le_bytes());
    file.extend_from_slice(png);
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!(".tmp-{}", std::process::id()));
    let temporary = PathBuf::from(temporary);
    let written = fs::create_dir_all(folder)
        .and_then(|()| fs::write(&temporary, &file))
        .and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
}

#[derive(Serialize)]
pub struct TextChunk {
    pub text: String,
    /// 全文的字数（按字符计）。
    pub total: usize,
    /// 这次给了多少字；小于 total 表示后面还有。
    pub shown: usize,
}

#[derive(Serialize, Clone)]
pub struct ImageView {
    /// PNG 的 data URL。
    pub url: String,
    /// 原图尺寸（不是这张 PNG 的尺寸）。
    pub width: u32,
    pub height: u32,
    /// 记录里保存的字节数。
    pub bytes: usize,
}

/// 最近预览过的缩略图（按内容 id 和长边上限），最多 `IMAGE_CACHE` 张。
/// 面板里同一张图会被卡片和预览各取一次，每次都要读全部格式、复核哈希再解码缩放（4K 截图约 190 ms）。
/// 内容清除（purge）、导入备份、换库、面板隐藏时清空，同一内容补齐格式时只清它那条；原尺寸（`max` 为空）的图太大，不缓存。
#[derive(Default)]
pub struct ImageCache(pub(super) Vec<((usize, u32), ImageView)>);
const IMAGE_CACHE: usize = 8;
const IMAGE_CACHE_MAX_URL: usize = 1 << 20;
impl ImageCache {
    pub fn clear(&mut self) {
        self.0.clear();
    }
    /// 这条内容变了（合并补齐了格式）：它所有尺寸的缩略图作废。
    pub(super) fn remove(&mut self, id: usize) {
        self.0.retain(|((cached, _), _)| *cached != id);
    }
    pub(super) fn get(&mut self, key: (usize, u32)) -> Option<ImageView> {
        let at = self.0.iter().position(|(k, _)| *k == key)?;
        let entry = self.0.remove(at);
        let view = entry.1.clone();
        self.0.push(entry);
        Some(view)
    }
    pub(super) fn put(&mut self, key: (usize, u32), view: &ImageView) {
        if view.url.len() > IMAGE_CACHE_MAX_URL {
            return;
        }
        self.0.retain(|(k, _)| *k != key);
        if self.0.len() >= IMAGE_CACHE {
            self.0.remove(0);
        }
        self.0.push((key, view.clone()));
    }
}

impl History {
    /// 全文的前 `limit` 个字；`limit` 为 None 时给全文。不是文字内容返回 None。
    pub fn full_text(&self, id: usize, limit: Option<usize>) -> Result<Option<TextChunk>, String> {
        let Some(content) = self.get(id)? else {
            return Ok(None);
        };
        let Some(text) = content.text_value() else {
            return Ok(None);
        };
        let total = text.chars().count();
        let text = match limit {
            Some(limit) if limit < total => text.chars().take(limit).collect(),
            _ => text,
        };
        let shown = total.min(limit.unwrap_or(total));
        Ok(Some(TextChunk { text, total, shown }))
    }

    /// 图片：长边缩到 `max` 以内；`max` 为 None 时给原尺寸。不是图片返回 None。
    pub fn image(&self, id: usize, max: Option<u32>) -> Result<Option<ImageView>, String> {
        if let Some(max) = max
            && let Some(view) = self.images.lock().unwrap().get((id, max))
        {
            return Ok(Some(view));
        }
        let Some(item) = self
            .db()
            .reader()
            .and_then(|reader| reader.metadata(id))
            .map_err(|error| user_message(&error))?
        else {
            return Ok(None);
        };
        if item.kind != "图片" {
            return Ok(None);
        }
        let disk = max.filter(|max| *max <= DISK_THUMB_MAX).and_then(|max| {
            let directory = self.store_directory()?;
            Some(directory.join(nianlai_store::THUMBS).join(format!(
                "{}-{max}.bin",
                nianlai_store::hash::hex(&item.fingerprint)
            )))
        });
        let cached = disk
            .as_deref()
            .and_then(|path| read_thumb(path, item.bytes));
        let view = match cached {
            Some(view) => view,
            None => {
                let Some(content) = self.get(id)? else {
                    return Ok(None);
                };
                let rendered = crate::platform::image::render(&content, max.unwrap_or(u32::MAX))?;
                if let Some(path) = &disk {
                    write_thumb(path, &rendered.png, rendered.width, rendered.height);
                }
                ImageView {
                    url: format!("data:image/png;base64,{}", base64(&rendered.png)),
                    width: rendered.width,
                    height: rendered.height,
                    bytes: content.bytes,
                }
            }
        };
        if let Some(max) = max {
            self.images.lock().unwrap().put((id, max), &view);
        }
        Ok(Some(view))
    }
}
