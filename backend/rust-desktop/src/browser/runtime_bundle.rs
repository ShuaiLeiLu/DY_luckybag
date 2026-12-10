use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::broadcast;

static PREPARATIONS: std::sync::LazyLock<broadcast::Sender<&'static str>> =
    std::sync::LazyLock::new(|| broadcast::channel(8).0);

pub fn runtime_preparations() -> broadcast::Receiver<&'static str> {
    PREPARATIONS.subscribe()
}

pub(super) struct Archive<'a> {
    name: &'static str,
    url: Option<&'a str>,
    digest: Option<&'a str>,
}

pub(super) const DRIVER: Archive<'static> = Archive {
    name: "driver",
    url: option_env!("ZHISUAN_DRIVER_URL"),
    digest: option_env!("ZHISUAN_DRIVER_SHA256"),
};
pub(super) const BROWSERS: Archive<'static> = Archive {
    name: "browsers",
    url: option_env!("ZHISUAN_BROWSERS_URL"),
    digest: option_env!("ZHISUAN_BROWSERS_SHA256"),
};

impl Archive<'_> {
    pub(super) fn destination(&self, legacy: &Path) -> PathBuf {
        match self.digest {
            Some(hash) if valid_digest(hash) => legacy.join("bundles").join(hash).join(self.name),
            _ => legacy.join(self.name),
        }
    }

    pub(super) async fn prepare(&self, legacy: &Path, required: &Path) -> io::Result<()> {
        if usable_file(required) {
            return Ok(());
        }
        let exe = std::env::current_exe()?;
        let adjacent = exe
            .parent()
            .ok_or_else(|| io::Error::other("找不到工作台目录"))?;
        #[cfg(target_os = "macos")]
        let resources = adjacent.parent().map(|contents| contents.join("Resources"));
        #[cfg(target_os = "macos")]
        let adjacent = resources
            .as_deref()
            .filter(|_| adjacent.ends_with("Contents/MacOS"))
            .unwrap_or(adjacent);
        self.prepare_from(legacy, required, adjacent).await
    }

    async fn prepare_from(
        &self,
        legacy: &Path,
        required: &Path,
        adjacent: &Path,
    ) -> io::Result<()> {
        let hash = self
            .digest
            .filter(|hash| valid_digest(hash))
            .ok_or_else(|| io::Error::other("未配置运行时安装包，请使用完整离线包"))?;
        let cache = legacy.join("bundles");
        fs::create_dir_all(&cache)?;
        let lock_path = cache.join(format!("{hash}.lock"));
        let _lock = tokio::task::spawn_blocking(move || {
            let lock = fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(lock_path)?;
            lock.lock()?;
            Ok::<_, io::Error>(lock)
        })
        .await??;
        let dest = cache.join(hash);
        let previous = cache.join(format!("{hash}.previous"));
        if !dest.exists() && previous.is_dir() {
            fs::rename(&previous, &dest)?;
        }
        if usable_file(required) {
            return Ok(());
        }
        let expected = required.strip_prefix(&dest).map_err(io::Error::other)?;
        let stage = cache.join(format!("{hash}.pending"));
        if stage.exists() {
            fs::remove_dir_all(&stage)?;
        }
        fs::create_dir(&stage)?;
        let _ = PREPARATIONS.send(self.name);
        let result = self.install(adjacent, &stage, &dest, expected, hash).await;
        let _ = fs::remove_dir_all(stage);
        result
    }

    async fn install(
        &self,
        adjacent: &Path,
        stage: &Path,
        dest: &Path,
        expected: &Path,
        hash: &str,
    ) -> io::Result<()> {
        let filename = format!("{}-{hash}.tar.gz", self.name);
        let archive = stage.join("runtime.tar.gz");
        let local = adjacent.join(&filename);
        if local.is_file() {
            tokio::fs::copy(local, &archive).await?;
        } else {
            let url = self
                .url
                .ok_or_else(|| io::Error::other("缺少运行时下载地址"))?;
            let client = reqwest::Client::builder()
                .https_only(true)
                .connect_timeout(Duration::from_secs(20))
                .timeout(Duration::from_secs(900))
                .build()
                .map_err(io::Error::other)?;
            download(client.get(url), &archive).await?;
        }
        let mut file = tokio::fs::File::open(&archive).await?;
        let mut digest = Sha256::new();
        let mut buf = vec![0; 128 * 1024];
        loop {
            let n = file.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            digest.update(&buf[..n]);
        }
        drop(file);
        if format!("{:x}", digest.finalize()) != hash {
            return Err(io::Error::other("运行时包 SHA-256 校验失败"));
        }
        let tree = stage.join("tree");
        fs::create_dir(&tree)?;
        let mut tar = tokio::process::Command::new(system_tar()?);
        #[cfg(windows)]
        tar.creation_flags(0x08000000);
        if !tar
            .arg("-xzf")
            .arg(archive)
            .arg("-C")
            .arg(&tree)
            .kill_on_drop(true)
            .status()
            .await?
            .success()
            || !usable_file(&tree.join(expected))
        {
            return Err(io::Error::other("运行时包不完整"));
        }
        let previous = dest.with_extension("previous");
        if previous.exists() {
            fs::remove_dir_all(&previous)?;
        }
        if !dest.exists() {
            return fs::rename(tree, dest);
        }
        fs::rename(dest, &previous)?;
        if let Err(err) = fs::rename(tree, dest) {
            fs::rename(&previous, dest)?;
            return Err(err);
        }
        fs::remove_dir_all(previous)
    }
}

async fn download(request: reqwest::RequestBuilder, archive: &Path) -> io::Result<()> {
    let mut response = request
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(io::Error::other)?;
    let mut out = tokio::fs::File::create(archive).await?;
    let mut size = 0;
    while let Some(chunk) = response.chunk().await.map_err(io::Error::other)? {
        size += chunk.len() as u64;
        if size > 1024 * 1024 * 1024 {
            return Err(io::Error::other("运行时包超过大小限制"));
        }
        out.write_all(&chunk).await?;
    }
    out.flush().await?;
    Ok(())
}

pub(super) fn directories(root: &Path, node: &str) -> (PathBuf, PathBuf) {
    let driver = root.join("driver");
    let browsers = root.join("browsers");
    let browser = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "chrome-win64/chrome.exe",
        ("linux", "x86_64") => "chrome-linux64/chrome",
        ("macos", "aarch64") => {
            "chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing"
        }
        ("macos", "x86_64") => {
            "chrome-mac-x64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing"
        }
        _ => return (DRIVER.destination(root), BROWSERS.destination(root)),
    };
    let driver = if usable_file(&driver.join(node))
        && usable_file(&driver.join("package/cli.js"))
        && fs::read(driver.join("package/package.json"))
            .ok()
            .and_then(|body| serde_json::from_slice::<serde_json::Value>(&body).ok())
            .is_some_and(|metadata| metadata["version"] == super::RUNTIME_VERSION)
    {
        driver
    } else {
        DRIVER.destination(root)
    };
    let browsers = if usable_file(&browsers.join("chromium-1228").join(browser)) {
        browsers
    } else {
        BROWSERS.destination(root)
    };
    (driver, browsers)
}

pub(super) fn usable_file(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|file| file.is_file() && file.len() != 0)
}

fn valid_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn system_tar() -> io::Result<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("SystemRoot")
            .map(|root| PathBuf::from(root).join("System32/tar.exe"))
            .ok_or_else(|| io::Error::other("无法定位系统 tar.exe"))
    }
    #[cfg(not(windows))]
    {
        Ok(PathBuf::from("/usr/bin/tar"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::tests::Temp;

    #[tokio::test]
    async fn interrupted_download_can_be_retried_from_an_empty_file() {
        use tokio::io::{AsyncBufReadExt, BufReader};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/runtime", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            for body in [b"part".as_slice(), b"complete"] {
                let (mut connection, _) = listener.accept().await.unwrap();
                let mut reader = BufReader::new(&mut connection);
                let mut line = String::new();
                reader.read_line(&mut line).await.unwrap();
                assert!(line.starts_with("GET /runtime "));
                while line != "\r\n" {
                    line.clear();
                    assert!(reader.read_line(&mut line).await.unwrap() > 0);
                }
                connection
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\n")
                    .await
                    .unwrap();
                connection.write_all(body).await.unwrap();
                connection.shutdown().await.unwrap();
            }
        });
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let temp = Temp::new();
        let archive = temp.0.join("runtime.tar.gz");
        assert!(download(client.get(&url), &archive).await.is_err());
        download(client.get(&url), &archive).await.unwrap();
        assert_eq!(fs::read(archive).unwrap(), b"complete");
        server.await.unwrap();
    }

    #[tokio::test]
    async fn offline_archive_is_verified_before_publish_and_reused_after_restart() {
        let tmp = Temp::new();
        let root = &tmp.0;
        fs::create_dir(root.join("driver")).unwrap();
        fs::write(root.join("driver/node"), b"fixture executable").unwrap();
        let archive = root.join("fixture.tar.gz");
        assert!(
            std::process::Command::new(system_tar().unwrap())
                .arg("-czf")
                .arg(&archive)
                .arg("-C")
                .arg(root)
                .arg("driver")
                .status()
                .unwrap()
                .success()
        );
        let bytes = fs::read(archive).unwrap();
        let hash = format!("{:x}", Sha256::digest(&bytes));
        let package = Archive {
            name: "driver",
            url: None,
            digest: Some(&hash),
        };
        let source = root.join(format!("driver-{hash}.tar.gz"));
        let cache = root.join("cache");
        let required = package.destination(&cache).join("node");
        fs::write(&source, b"truncated").unwrap();
        assert!(package.prepare_from(&cache, &required, root).await.is_err());
        assert!(!required.exists());
        fs::write(&source, bytes).unwrap();
        let (one, two) = tokio::join!(
            package.prepare_from(&cache, &required, root),
            package.prepare_from(&cache, &required, root)
        );
        one.unwrap();
        two.unwrap();
        fs::write(&required, []).unwrap();
        package.prepare_from(&cache, &required, root).await.unwrap();
        fs::remove_file(source).unwrap();
        package.prepare(&cache, &required).await.unwrap();
        assert_eq!(fs::read(required).unwrap(), b"fixture executable");
    }
}
