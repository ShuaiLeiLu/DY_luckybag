use std::{env, fmt::Write, fs, path::PathBuf};

fn main() {
    let manifest = "../../../frontend/web-assets.txt";
    println!("cargo:rerun-if-changed={manifest}");
    let list = fs::read_to_string(manifest).expect("read web asset manifest");
    let mut names: Vec<_> = list.lines().collect();
    names.sort_unstable();
    assert!(
        names.windows(2).all(|w| w[0] != w[1]),
        "duplicate web asset"
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut table = String::from("&[\n");
    let mut text = Vec::new();
    for name in names {
        assert!(
            !name.is_empty()
                && !name.starts_with('.')
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')),
            "invalid web asset: {name}"
        );
        let path = format!("../../../frontend/web/{name}");
        if name.ends_with(".mp3") {
            writeln!(table, r#"({name:?}, Asset::Raw(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/", {path:?})))),"#).unwrap();
        } else {
            println!("cargo:rerun-if-changed={path}");
            let start = text.len();
            text.extend(fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}")));
            writeln!(table, "({name:?}, Asset::Text({start}..{})),", text.len()).unwrap();
        }
    }
    table.push_str("]\n");
    fs::write(out.join("index.rs"), table).unwrap();
    fs::write(out.join("text-size.rs"), text.len().to_string()).unwrap();
    fs::write(
        out.join("web-text.deflate"),
        miniz_oxide::deflate::compress_to_vec(&text, 9),
    )
    .unwrap();
}
