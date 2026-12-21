//! The browser application inside the binary (RFC 005 rule 33; PR-74a). When `FLORN_APP_BUNDLE`
//! names the folder `ci/bundle.sh` made (`bundle/florn-app-NAME`), every file of it but
//! `serve.py` and the `examples/` folder is embedded in the runner, to be served by `florn app`; the build **checks each
//! file against the bundle's own list of SHA-256 digests** (`bundle/florn-app-NAME.files.sha256`,
//! next to the folder, the list the release publishes) and fails on a file that differs, a file
//! the list does not name or a name the folder does not hold. With no variable (a build from
//! source, `cargo install florn`) the table is empty and `florn app` says where to get the
//! application. Nothing is read at run time, and nothing but the bundle's files is embedded.
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const VARIABLE: &str = "FLORN_APP_BUNDLE";

fn main() {
    println!("cargo:rerun-if-env-changed={VARIABLE}");
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("app_files.rs");
    let mut table = String::from("pub static FILES: &[(&str, &[u8])] = &[\n");
    if let Some(folder) = std::env::var_os(VARIABLE) {
        let folder = PathBuf::from(folder);
        println!("cargo:rerun-if-changed={}", folder.display());
        for (name, path) in embedded(&folder) {
            println!("cargo:rerun-if-changed={}", path.display());
            let path = path.canonicalize().expect("canonical path");
            let _ = writeln!(
                table,
                "    ({name:?}, include_bytes!({:?})),",
                path.to_string_lossy()
            );
        }
        println!("cargo:rustc-cfg=florn_app_embedded");
    }
    table.push_str("];\n");
    std::fs::write(out, table).expect("write the table");
    println!("cargo::rustc-check-cfg=cfg(florn_app_embedded)");
}

/// The files to embed, as `(served path, file)`, once checked against the digests.
fn embedded(folder: &Path) -> BTreeMap<String, PathBuf> {
    let list = digests_of(folder);
    let mut found = BTreeMap::new();
    walk(folder, folder, &mut found);
    found.remove("/serve.py");
    // The examples are in the tarball to be read and run beside the scenarios; they are not the
    // application, and the runner neither holds them nor serves them.
    found.retain(|name, _| !name.starts_with("/examples/"));
    let mut listed: BTreeMap<String, String> = list;
    listed.remove("/serve.py");
    listed.retain(|name, _| !name.starts_with("/examples/"));
    for (name, path) in &found {
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("cannot read {name}: {e}"));
        let digest = hex(&Sha256::digest(&bytes));
        match listed.remove(name) {
            Some(want) if want == digest => {}
            Some(want) => panic!(
                "the application bundle's file {name} has the digest {digest}, and the list says {want}"
            ),
            None => {
                panic!("the application bundle holds {name}, which its digest list does not name")
            }
        }
    }
    if let Some(name) = listed.keys().next() {
        panic!("the application bundle's digest list names {name}, which the folder does not hold");
    }
    assert!(
        found.contains_key("/index.html"),
        "the application bundle has no index.html"
    );
    found
}

/// The list `ci/bundle.sh` writes beside the folder: `sha256sum` lines, `./path` relative to it.
fn digests_of(folder: &Path) -> BTreeMap<String, String> {
    let name = folder
        .file_name()
        .expect("the bundle folder has a name")
        .to_string_lossy()
        .into_owned();
    let list = folder.with_file_name(format!("{name}.files.sha256"));
    println!("cargo:rerun-if-changed={}", list.display());
    let text = std::fs::read_to_string(&list).unwrap_or_else(|e| {
        panic!(
            "cannot read the bundle's digest list {}: {e}",
            list.display()
        )
    });
    let mut map = BTreeMap::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let (digest, file) = line
            .split_once("  ")
            .unwrap_or_else(|| panic!("a line of the digest list is not `digest  ./path`: {line}"));
        let file = file
            .strip_prefix("./")
            .unwrap_or_else(|| panic!("a path of the digest list does not start with ./: {file}"));
        assert!(
            map.insert(format!("/{file}"), digest.to_string()).is_none(),
            "{file} is listed twice"
        );
    }
    map
}

fn walk(root: &Path, dir: &Path, found: &mut BTreeMap<String, PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .map(|e| e.expect("directory entry").path())
        .collect();
    entries.sort();
    for path in entries {
        let meta = std::fs::symlink_metadata(&path).expect("metadata");
        if meta.is_dir() {
            walk(root, &path, found);
        } else if meta.is_file() {
            let rel = path.strip_prefix(root).expect("below the root");
            let name = format!(
                "/{}",
                rel.components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/")
            );
            assert!(
                name.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
                    && !name.contains(".."),
                "a file name of the bundle is outside [A-Za-z0-9._/-]: {name}"
            );
            found.insert(name, path);
        } else {
            panic!(
                "the bundle holds something that is not a file: {}",
                path.display()
            );
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}
