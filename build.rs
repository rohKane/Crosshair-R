// Packs the built Game Bar widget (Widget\bin\Layout, from build.ps1) into the exe, so Crosshair.exe alone
// can install it. Pack: deflate of [count u32] then per file [path len u32][path][size u32][bytes], paths
// relative to the layout with '\'; the C++ runtime package, when there, is "#deps\<file>".
// No widget built yet: an empty pack, and the app says the widget isn't included.
use std::path::{Path, PathBuf};

fn files(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        if p.is_dir() {
            files(&p, base, out);
        } else {
            let rel = p.strip_prefix(base).unwrap().to_string_lossy().replace('/', "\\");
            out.push((rel, p));
        }
    }
}

fn main() {
    // Embeds app.manifest (per-monitor DPI awareness, so window positions are real screen pixels).
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("app.manifest");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());

    // The exe's icon (the logo), and the logo as raw RGBA for the window and sidebar.
    std::fs::write(PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("icon.rc"), format!("1 ICON \"{}\"\n", Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("CrosshairR.ico").display().to_string().replace('\\', "\\\\"))).unwrap();
    embed_resource::compile(PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("icon.rc"), embed_resource::NONE).manifest_optional().unwrap();
    println!("cargo:rerun-if-changed=assets/CrosshairR.ico");
    println!("cargo:rerun-if-changed=assets/logo-64.png");
    let dec = png::Decoder::new(std::fs::File::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("logo-64.png")).unwrap());
    let mut reader = dec.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert!(info.width == 64 && info.height == 64 && info.color_type == png::ColorType::Rgba, "logo-64.png must be 64x64 RGBA");
    std::fs::write(PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("logo64.rgba"), &buf[..info.buffer_size()]).unwrap();

    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let layout = root.join("Widget").join("bin").join("Layout");
    let deps = root.join("Widget").join("bin").join("Microsoft.VCLibs.x64.14.00.appx");
    println!("cargo:rerun-if-changed={}", layout.display());
    println!("cargo:rerun-if-changed={}", deps.display());
    println!("cargo:rerun-if-changed=build.rs");

    let mut list = Vec::new();
    files(&layout, &layout, &mut list);
    let mut version = String::new();
    let pack = if list.iter().any(|(r, _)| r == "AppxManifest.xml") {
        if deps.exists() {
            list.push(("#deps\\Microsoft.VCLibs.x64.14.00.appx".into(), deps.clone()));
        }
        let mut raw = Vec::new();
        raw.extend_from_slice(&(list.len() as u32).to_le_bytes());
        for (rel, p) in &list {
            let bytes = std::fs::read(p).unwrap();
            if rel == "AppxManifest.xml" {
                let text = String::from_utf8_lossy(&bytes);
                let id = text.find("<Identity").unwrap_or(0);
                if let Some(i) = text[id..].find("Version=\"") {
                    let v = &text[id + i + 9..];
                    version = v[..v.find('"').unwrap_or(0)].to_string();
                }
            }
            raw.extend_from_slice(&(rel.len() as u32).to_le_bytes());
            raw.extend_from_slice(rel.as_bytes());
            raw.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            raw.extend_from_slice(&bytes);
        }
        miniz_oxide::deflate::compress_to_vec(&raw, 9)
    } else {
        println!("cargo:warning=No widget in Widget\\bin\\Layout (run build.ps1): the app is built without it.");
        Vec::new()
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("widget.pack");
    std::fs::write(out, pack).unwrap();
    println!("cargo:rustc-env=WIDGET_VERSION={version}");
}
