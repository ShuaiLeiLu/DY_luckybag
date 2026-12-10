use flate2::read::MultiGzDecoder;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::error::Error;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek};
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Entry = (PathBuf, u64);

fn contents(archive: &Path) -> Result<Vec<Entry>> {
    let mut reader = BufReader::new(File::open(archive)?);
    let mut magic = [0; 2];
    reader.read_exact(&mut magic)?;
    reader.rewind()?;
    let mut files = Vec::new();
    if magic == [0x1f, 0x8b] {
        let mut tar = tar::Archive::new(MultiGzDecoder::new(reader));
        for entry in tar.entries()? {
            let entry = entry?;
            if entry.header().entry_type().is_file() {
                files.push((entry.path()?.into_owned(), entry.size()));
            }
        }
    } else {
        let mut zip = zip::ZipArchive::new(reader)?;
        for index in 0..zip.len() {
            let entry = zip.by_index_raw(index)?;
            if !entry.is_dir() {
                files.push((PathBuf::from(entry.name()), entry.size()));
            }
        }
    }
    Ok(files)
}

fn inspect(path: &Path, kind: &str, platform: &str, parts: &[&Path]) -> Result<Value> {
    let mut files = contents(path)?;
    let (shell, service, launcher) = match platform {
        "Windows-x64" => (
            "ZhisuanLocal.exe",
            "zhisuan-service.exe",
            Some("start-production.ps1"),
        ),
        "Linux-x64" => (
            "zhisuan-local",
            "zhisuan-service",
            Some("zhisuan-local.desktop"),
        ),
        "macOS-x64" | "macOS-arm64" => {
            files.retain(|(name, _)| !name.starts_with("__MACOSX"));
            ("ZhisuanLocal", "zhisuan-service", None)
        }
        _ => return Err(format!("Unknown platform: {platform}").into()),
    };
    let mut shells = files
        .iter()
        .filter(|(name, _)| name.file_name() == Some(OsStr::new(shell)));
    let Some((entry, desktop_bytes)) = shells.next() else {
        return Err(format!("{}: missing desktop executable", path.display()).into());
    };
    if shells.next().is_some() {
        return Err(format!("{}: duplicate desktop executable", path.display()).into());
    }
    if kind != "control" {
        if let Some(launcher) = launcher {
            let expected = entry.with_file_name(launcher);
            if files.iter().filter(|(name, _)| *name == expected).count() != 1 {
                return Err(format!(
                    "{}: expected one launcher beside executable",
                    path.display()
                )
                .into());
            }
        }
        let mut embedded = Vec::new();
        for (name, _) in &files {
            if name.file_name() == Some(OsStr::new(service))
                || name.iter().any(|part| {
                    matches!(
                        part.to_str(),
                        Some("playwright" | "chrome.exe" | "chrome" | "node" | "node.exe")
                    )
                })
            {
                return Err(format!(
                    "{}: unexpected bundled file {}",
                    path.display(),
                    name.display()
                )
                .into());
            }
            if let Some(base) = name
                .file_name()
                .and_then(OsStr::to_str)
                .filter(|n| n.ends_with(".tar.gz"))
            {
                embedded.push(OsStr::new(base));
            }
        }
        let mut expected = Vec::new();
        if kind == "bundled" {
            for part in parts {
                expected.push(part.file_name().ok_or("Missing runtime archive filename")?);
            }
        }
        expected.sort_unstable();
        embedded.sort_unstable();
        if embedded != expected {
            return Err(format!("{}: wrong embedded runtime archives", path.display()).into());
        }
    }
    let mut hash = Sha256::new();
    let download = io::copy(&mut File::open(path)?, &mut hash)?;
    let unpacked = files
        .iter()
        .try_fold(0u64, |sum, (_, size)| sum.checked_add(*size))
        .ok_or("Unpacked file size overflow")?;
    let mut result = json!({"download_bytes":download, "unpacked_file_bytes":unpacked,
        "desktop_executable_bytes":desktop_bytes, "sha256":format!("{:x}",hash.finalize())});
    if kind != "control" {
        let mut runtime_bytes = 0;
        for (name, size) in &files {
            if parts
                .iter()
                .any(|part| part.file_name() == name.file_name())
            {
                runtime_bytes += size;
            }
        }
        result["embedded_runtime_archive_bytes"] = json!(runtime_bytes);
        result["other_file_bytes"] = json!(unpacked - desktop_bytes - runtime_bytes);
    }
    files
        .sort_unstable_by(|(a, a_bytes), (b, b_bytes)| b_bytes.cmp(a_bytes).then_with(|| a.cmp(b)));
    result["largest_files"] = files.iter().take(5).map(|(name, bytes)| {
        json!({"path":name.to_string_lossy().replace('\\', "/"), "bytes":bytes})
    }).collect::<Vec<_>>().into();
    Ok(result)
}

fn run() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let platform = args
        .next()
        .and_then(|s| s.into_string().ok())
        .ok_or("Missing platform")?;
    let paths: Vec<PathBuf> = args.map(PathBuf::from).collect();
    let (control, light, bundled, driver, browsers) = match paths.as_slice() {
        [light, bundled, driver, browsers] => (None, light, bundled, driver, browsers),
        [control, light, bundled, driver, browsers] => {
            (Some(control), light, bundled, driver, browsers)
        }
        _ => {
            return Err(
                "Usage: measure-candidate PLATFORM [CONTROL] LIGHT BUNDLED DRIVER BROWSERS".into(),
            );
        }
    };
    let parts = [driver.as_path(), browsers.as_path()];
    let mut report = json!({
        "platform":platform,
        "archives":{"light":inspect(light,"light",&platform,&parts)?, "bundled":inspect(bundled,"bundled",&platform,&parts)?},
        "driver_archive_bytes":fs::metadata(driver)?.len(), "browser_archive_bytes":fs::metadata(browsers)?.len()
    });
    if let Some(control) = control {
        let baseline = inspect(control, "control", &platform, &parts)?;
        let original = baseline["download_bytes"]
            .as_u64()
            .ok_or("Invalid historical size")?;
        for kind in ["light", "bundled"] {
            let current = report["archives"][kind]["download_bytes"]
                .as_u64()
                .ok_or("Invalid candidate size")?;
            if kind == "light" && current >= original {
                return Err(format!(
                    "{platform}: light archive must be smaller than historical package"
                )
                .into());
            }
            report[format!("{kind}_download_bytes_saved")] =
                json!(i128::from(original) - i128::from(current));
        }
        report["archives"]["control"] = baseline;
    }
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};

    #[test]
    fn bundled_file_totals_reconcile_and_equal_sizes_sort_by_path() -> Result<()> {
        let mut archive = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
        for (name, size) in [
            ("zhisuan-local", 20),
            ("zhisuan-local.desktop", 3),
            ("driver.tar.gz", 5),
            ("browsers.tar.gz", 30),
            ("b.txt", 2),
            ("a.txt", 2),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_size(size);
            header.set_mode(0o644);
            archive.append_data(&mut header, name, vec![0; size as usize].as_slice())?;
        }
        let compressed = archive.into_inner()?.finish()?;
        let path =
            std::env::temp_dir().join(format!("measure-bundled-{}.tar.gz", std::process::id()));
        {
            use std::io::Write;
            File::create_new(&path)?.write_all(&compressed)?;
        }
        let report = inspect(
            &path,
            "bundled",
            "Linux-x64",
            &[Path::new("driver.tar.gz"), Path::new("browsers.tar.gz")],
        );
        fs::remove_file(path)?;
        let report = report?;
        assert_eq!(report["unpacked_file_bytes"], 62);
        assert_eq!(report["desktop_executable_bytes"], 20);
        assert_eq!(report["embedded_runtime_archive_bytes"], 35);
        assert_eq!(report["other_file_bytes"], 7);
        assert_eq!(report["largest_files"][0]["path"], "browsers.tar.gz");
        assert_eq!(report["largest_files"][4]["path"], "a.txt");
        Ok(())
    }
}
