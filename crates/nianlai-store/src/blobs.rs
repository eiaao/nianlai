//! 图片正文文件（v5）。
//!
//! 图片类内容的每个格式（PNG、CF_DIBV5……）都按格式指纹存成一个文件：
//! `<数据目录>\images\<指纹前两位>\<指纹十六进制>`，库里 formats.external=1、data 留空。
//! 指纹就是这段字节的哈希，所以同样的字节只有一份文件，文件内容也能在读的时候复核。
//!
//! 生命周期：
//! - 写：先写临时文件、fsync、再改名；全部写好之后才提交引用它的数据库事务。
//!   事务没提交成功，文件就成了没人引用的孤儿，由清理收走。
//! - 删：内容物理删除时不碰文件。`collect_garbage` 统一清理：只有现役库、存档快照、迁移前备份、
//!   恢复存档时留下的旧库都不再引用，且一小时内没被写过的文件才删。快照恢复回来的库因此总能找到它的图片。
//! - 缩略图：`<数据目录>\thumbs\` 里按内容指纹缓存，内容不在现役库里了就清掉。
use crate::{
    content::{Fingerprint, Hash},
    *,
};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::Write,
};

pub const IMAGES: &str = "images";
pub const THUMBS: &str = "thumbs";
/// 刚写下的文件可能属于还没提交的事务；清理只动这么久以前的。
const GRACE: Duration = Duration::from_secs(60 * 60);

static TEMPORARY: AtomicU64 = AtomicU64::new(0);

pub fn images(directory: &Path) -> PathBuf {
    directory.join(IMAGES)
}

pub fn path(images: &Path, fingerprint: &Fingerprint) -> PathBuf {
    let name = hash::hex(fingerprint);
    images.join(&name[..2]).join(name)
}

/// 写一个格式的正文。同名文件已经存在且内容对得上就不重写，只刷新修改时间，
/// 免得清理在“刚确认存在、事务还没提交”的间隙里把它当孤儿删掉。
pub(crate) fn write(
    images: &Path,
    fingerprint: &Fingerprint,
    bytes: &[u8],
    hash: Hash,
) -> Result<()> {
    let target = path(images, fingerprint);
    if let Ok(existing) = fs::read(&target)
        && hash(&existing).is_ok_and(|found| found == *fingerprint)
    {
        File::options()
            .write(true)
            .open(&target)?
            .set_modified(SystemTime::now())?;
        return Ok(());
    }
    let folder = target.parent().expect("图片文件总在子目录里");
    fs::create_dir_all(folder)?;
    let temporary = folder.join(format!(
        "{}.tmp-{}-{}",
        hash::hex(fingerprint),
        std::process::id(),
        TEMPORARY.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> Result<()> {
        let mut file = File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, &target)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// 读一个格式的正文并复核指纹。文件不见了或内容不对都报错，不返回半截数据。
pub(crate) fn read(images: &Path, fingerprint: &Fingerprint, hash: Hash) -> Result<Vec<u8>> {
    let bytes = fs::read(path(images, fingerprint)).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            Error::Invalid("image_missing")
        } else {
            error.into()
        }
    })?;
    if hash(&bytes).map_err(|_| Error::Invalid("hash_failed"))? != *fingerprint {
        return Err(Error::Invalid("image_damaged"));
    }
    Ok(bytes)
}

fn fingerprint(value: Vec<u8>) -> Option<Fingerprint> {
    value.try_into().ok()
}

/// 一个库里引用的图片文件指纹。v5 之前的库没有 external 列，图片都在库里，什么也不引用。
fn referenced(db: &Path, into: &mut HashSet<Fingerprint>) -> Result<()> {
    let c = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    c.busy_timeout(Duration::from_secs(5))?;
    let columns: i64 = c.query_row(
        "SELECT count(*) FROM pragma_table_info('formats') WHERE name='external'",
        [],
        |r| r.get(0),
    )?;
    if columns == 0 {
        return Ok(());
    }
    let mut statement = c.prepare("SELECT fingerprint FROM formats WHERE external=1")?;
    for row in statement.query_map([], |r| r.get::<_, Vec<u8>>(0))? {
        into.extend(fingerprint(row?));
    }
    Ok(())
}

/// 现役库里所有内容的指纹（缩略图按它命名）。
fn live_contents(db: &Path) -> Result<HashSet<Fingerprint>> {
    let c = schema::readonly(db)?;
    let mut statement = c.prepare("SELECT fingerprint FROM contents")?;
    let rows = statement.query_map([], |r| r.get::<_, Vec<u8>>(0))?;
    let mut found = HashSet::new();
    for row in rows {
        found.extend(fingerprint(row?));
    }
    Ok(found)
}

/// 会被恢复成现役库的那些库文件：现役库、存档快照、迁移前备份、恢复存档时留下的旧库。
fn databases(directory: &Path) -> Vec<PathBuf> {
    let mut found = vec![directory.join("history.db")];
    let listed = |folder: &Path, keep: &dyn Fn(&str) -> bool| -> Vec<PathBuf> {
        fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_name().to_str().is_some_and(keep))
            .map(|entry| entry.path())
            .filter(|path| path.is_file())
            .collect()
    };
    found.extend(listed(&directory.join("snapshots"), &|name| {
        name.ends_with(".db")
    }));
    found.extend(listed(&directory.join("backups"), &|name| {
        name.ends_with(".db")
    }));
    found.extend(listed(directory, &|name| {
        name.starts_with("history.db.before-restore-")
    }));
    found
}

fn stale(metadata: &fs::Metadata) -> bool {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.elapsed().ok())
        .is_some_and(|age| age >= GRACE)
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Garbage {
    pub images: usize,
    pub image_bytes: u64,
    pub thumbnails: usize,
}

/// 清掉没人引用的图片文件和缩略图。任何一个库读不出来就什么都不删。
pub fn collect_garbage(directory: &Path) -> Result<Garbage> {
    let mut keep = HashSet::new();
    for db in databases(directory) {
        referenced(&db, &mut keep)?;
    }
    let mut garbage = Garbage::default();
    for folder in fs::read_dir(images(directory))
        .into_iter()
        .flatten()
        .flatten()
    {
        for entry in fs::read_dir(folder.path()).into_iter().flatten().flatten() {
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if !metadata.is_file() || !stale(&metadata) {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_str().unwrap_or_default();
            let wanted = name.len() == 64
                && hash::parse_hex(name).is_some_and(|fingerprint| keep.contains(&fingerprint));
            if !wanted && fs::remove_file(entry.path()).is_ok() {
                garbage.images += 1;
                garbage.image_bytes += metadata.len();
            }
        }
    }
    let live = live_contents(&directory.join("history.db"))?;
    for entry in fs::read_dir(directory.join(THUMBS))
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name();
        let name = name.to_str().unwrap_or_default();
        let wanted = name
            .get(..64)
            .and_then(hash::parse_hex)
            .is_some_and(|fingerprint| live.contains(&fingerprint));
        if !wanted
            && entry.metadata().is_ok_and(|m| m.is_file())
            && fs::remove_file(entry.path()).is_ok()
        {
            garbage.thumbnails += 1;
        }
    }
    Ok(garbage)
}

/// 图片文件和缩略图一共占多少（存储管理页显示）。
pub fn usage(directory: &Path) -> (usize, u64) {
    let mut count = 0;
    let mut bytes = 0;
    let mut add = |path: &Path| {
        if let Ok(metadata) = fs::metadata(path)
            && metadata.is_file()
        {
            count += 1;
            bytes += metadata.len();
        }
    };
    for folder in fs::read_dir(images(directory))
        .into_iter()
        .flatten()
        .flatten()
    {
        for entry in fs::read_dir(folder.path()).into_iter().flatten().flatten() {
            add(&entry.path());
        }
    }
    for entry in fs::read_dir(directory.join(THUMBS))
        .into_iter()
        .flatten()
        .flatten()
    {
        add(&entry.path());
    }
    (count, bytes)
}
