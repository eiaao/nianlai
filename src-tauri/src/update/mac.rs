//! macOS 原地更新：挂载 DMG，把 .app 拷到临时位置并校验签名，再原子替换当前 .app。
//! 任何一步失败都保留旧 .app。

use super::package::directory_writable;
use nianlai_i18n::t;
use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const NOT_WRITABLE: &str = t!(UPDATE_ERR_MAC_NOT_WRITABLE);

/// 当前运行的 .app 路径：`…/Nianlai.app/Contents/MacOS/<可执行文件>` 往上三级。
pub fn bundle_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let app = exe.ancestors().nth(3)?.to_path_buf();
    (app.extension() == Some(OsStr::new("app"))).then_some(app)
}

/// 是否有条件原地更新；没有时返回给用户看的原因。
pub fn install_block() -> Option<String> {
    let Some(app) = bundle_path() else {
        return Some(t!(UPDATE_ERR_APP_NOT_FOUND).into());
    };
    match app.parent() {
        Some(parent) if directory_writable(parent) => None,
        _ => Some(NOT_WRITABLE.into()),
    }
}

fn run(program: &str, args: &[&OsStr]) -> Result<(), String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|_| t!(UPDATE_ERR_RUN, program = program))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(t!(UPDATE_ERR_RUN_FAILED, program = program))
    }
}

fn plist_value(app: &Path, key: &str) -> Option<String> {
    let output = Command::new("/usr/libexec/PlistBuddy")
        .arg("-c")
        .arg(format!("Print :{key}"))
        .arg(app.join("Contents/Info.plist"))
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

struct Mounted<'a>(&'a Path);
impl Drop for Mounted<'_> {
    fn drop(&mut self) {
        let _ = run(
            "/usr/bin/hdiutil",
            &["detach".as_ref(), self.0.as_os_str(), "-force".as_ref()],
        );
    }
}

pub fn install(dmg: &Path, work: &Path) -> Result<(), String> {
    let current = bundle_path().ok_or(t!(UPDATE_ERR_APP_NOT_FOUND))?;
    let parent = current
        .parent()
        .ok_or(t!(UPDATE_ERR_APP_NOT_FOUND))?
        .to_path_buf();
    if !directory_writable(&parent) {
        return Err(NOT_WRITABLE.into());
    }
    let name = current
        .file_name()
        .ok_or(t!(UPDATE_ERR_APP_NOT_FOUND))?
        .to_string_lossy()
        .into_owned();
    let pid = std::process::id();
    let staged = parent.join(format!(".update-{pid}-{name}"));
    let backup = parent.join(format!(".old-{pid}-{name}"));
    let _ = fs::remove_dir_all(&staged);

    let mount = work.join("mnt");
    fs::create_dir_all(&mount).map_err(|_| t!(UPDATE_ERR_TEMP).to_owned())?;
    run(
        "/usr/bin/hdiutil",
        &[
            "attach".as_ref(),
            "-nobrowse".as_ref(),
            "-readonly".as_ref(),
            "-noautoopen".as_ref(),
            "-mountpoint".as_ref(),
            mount.as_os_str(),
            dmg.as_os_str(),
        ],
    )
    .map_err(|_| t!(UPDATE_ERR_MOUNT).to_owned())?;
    let copied = {
        let _mounted = Mounted(&mount);
        let source = find_app(&mount)?;
        run("/usr/bin/ditto", &[source.as_os_str(), staged.as_os_str()])
            .map_err(|_| t!(UPDATE_ERR_COPY).to_owned())
    };
    let verified = copied.and_then(|()| verify(&staged, &current));
    if let Err(error) = verified {
        let _ = fs::remove_dir_all(&staged);
        return Err(error);
    }

    // 先移走旧的再移入新的，失败就还原。
    fs::rename(&current, &backup).map_err(|_| {
        let _ = fs::remove_dir_all(&staged);
        t!(UPDATE_ERR_REPLACE_KEPT).to_owned()
    })?;
    if fs::rename(&staged, &current).is_err() {
        let _ = fs::rename(&backup, &current);
        let _ = fs::remove_dir_all(&staged);
        return Err(t!(UPDATE_ERR_REPLACE_RESTORED).into());
    }
    let _ = fs::remove_dir_all(&backup);
    Ok(())
}

fn find_app(mount: &Path) -> Result<PathBuf, String> {
    let mut apps = fs::read_dir(mount)
        .map_err(|_| t!(UPDATE_ERR_IMAGE_READ).to_owned())?
        .flatten()
        .filter(|entry| {
            entry.path().extension() == Some(OsStr::new("app"))
                && entry.file_type().is_ok_and(|kind| kind.is_dir())
        })
        .map(|entry| entry.path());
    match (apps.next(), apps.next()) {
        (Some(app), None) => Ok(app),
        _ => Err(t!(UPDATE_ERR_PACKAGE).into()),
    }
}

fn verify(staged: &Path, current: &Path) -> Result<(), String> {
    run(
        "/usr/bin/codesign",
        &[
            "--verify".as_ref(),
            "--deep".as_ref(),
            "--strict".as_ref(),
            staged.as_os_str(),
        ],
    )
    .map_err(|_| t!(UPDATE_ERR_MAC_SIGNATURE).to_owned())?;
    let (new_id, old_id) = (
        plist_value(staged, "CFBundleIdentifier"),
        plist_value(current, "CFBundleIdentifier"),
    );
    if new_id.is_none() || new_id != old_id {
        return Err(t!(UPDATE_ERR_MAC_IDENTITY).into());
    }
    Ok(())
}

/// 用新的 .app 启动一个新实例，并让它等当前进程退出后再初始化。
pub fn relaunch() -> Result<(), String> {
    let app = bundle_path().ok_or(t!(UPDATE_ERR_APP_NOT_FOUND))?;
    Command::new("/usr/bin/open")
        .arg("-n")
        .arg(&app)
        .arg("--args")
        .arg(super::process::WAIT_ARG)
        .arg(std::process::id().to_string())
        .spawn()
        .map(drop)
        .map_err(|_| t!(UPDATE_ERR_MAC_REOPEN).to_owned())
}
