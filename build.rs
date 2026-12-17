use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn render_icon_bgra(size: usize) -> Vec<u8> {
    let mut pixels = vec![0u32; size * size];
    let s = size as f32;
    let scale = s / 32.0;

    let bg_r = 40u32;
    let bg_g = 40u32;
    let bg_b = 44u32;

    let center = (s - 1.0) * 0.5;
    let half = 13.2 * scale;
    let radius = 5.5 * scale;

    for y in 0..size {
        for x in 0..size {
            let fx = x as f32;
            let fy = y as f32;
            let dx = (fx - center).abs() - (half - radius);
            let dy = (fy - center).abs() - (half - radius);
            let dist = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt()
                + dx.min(0.0).max(dy.min(0.0))
                - radius;

            let alpha = (0.5 - dist).clamp(0.0, 1.0);
            if alpha > 0.0 {
                let border_t = (1.2 * scale - dist.abs()).clamp(0.0, 1.0) * 0.22;
                let r = (bg_r as f32 + 90.0 * border_t).min(255.0) as u32;
                let g = (bg_g as f32 + 90.0 * border_t).min(255.0) as u32;
                let b = (bg_b as f32 + 95.0 * border_t).min(255.0) as u32;
                let a = (alpha * 255.0) as u32;
                pixels[y * size + x] = (a << 24) | (r << 16) | (g << 8) | b;
            }
        }
    }

    let mut draw_line = |x0: f32, y0: f32, x1: f32, y1: f32, thickness: f32| {
        let x0 = x0 * scale;
        let y0 = y0 * scale;
        let x1 = x1 * scale;
        let y1 = y1 * scale;
        let th = (thickness * scale).max(0.75);

        let min_x = (x0.min(x1) - th - 1.5).floor().max(0.0) as usize;
        let max_x = (x0.max(x1) + th + 1.5).ceil().min((size - 1) as f32) as usize;
        let min_y = (y0.min(y1) - th - 1.5).floor().max(0.0) as usize;
        let max_y = (y0.max(y1) + th + 1.5).ceil().min((size - 1) as f32) as usize;

        let vx = x1 - x0;
        let vy = y1 - y0;
        let len_sq = vx * vx + vy * vy;

        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let wx = px as f32 - x0;
                let wy = py as f32 - y0;
                let t = if len_sq > 0.0001 {
                    ((wx * vx + wy * vy) / len_sq).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let cx = x0 + t * vx;
                let cy = y0 + t * vy;
                let d = ((px as f32 - cx).powi(2) + (py as f32 - cy).powi(2)).sqrt();
                let cov = (th + 0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let dst = pixels[py * size + px];
                    let da = ((dst >> 24) & 0xFF) as f32 / 255.0;
                    let dr = ((dst >> 16) & 0xFF) as f32;
                    let dg = ((dst >> 8) & 0xFF) as f32;
                    let db = (dst & 0xFF) as f32;

                    let fg = 242.0;
                    let nr = (fg * cov + dr * (1.0 - cov)).clamp(0.0, 255.0) as u32;
                    let ng = (fg * cov + dg * (1.0 - cov)).clamp(0.0, 255.0) as u32;
                    let nb = (fg * cov + db * (1.0 - cov)).clamp(0.0, 255.0) as u32;
                    let na = ((cov + da * (1.0 - cov)).clamp(0.0, 1.0) * 255.0) as u32;
                    pixels[py * size + px] = (na << 24) | (nr << 16) | (ng << 8) | nb;
                }
            }
        }
    };

    let bx = 15.2f32;
    let th = 1.18f32;
    draw_line(bx, 7.5, bx, 23.5, th);
    draw_line(bx, 7.5, bx + 4.8, 11.8, th);
    draw_line(bx + 4.8, 11.8, bx - 4.4, 19.5, th);
    draw_line(bx, 23.5, bx + 4.8, 19.2, th);
    draw_line(bx + 4.8, 19.2, bx - 4.4, 11.5, th);

    // DIB inside ICO is bottom-up BGRA + 1-bit AND mask
    let mut dib = Vec::new();
    // BITMAPINFOHEADER (40 bytes)
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(size as i32).to_le_bytes());
    dib.extend_from_slice(&((size * 2) as i32).to_le_bytes()); // height * 2 (XOR + AND)
    dib.extend_from_slice(&1u16.to_le_bytes()); // planes
    dib.extend_from_slice(&32u16.to_le_bytes()); // bpp
    dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    let xor_bytes = (size * size * 4) as u32;
    let mask_row_bytes = ((size + 31) / 32) * 4;
    let and_bytes = (mask_row_bytes * size) as u32;
    dib.extend_from_slice(&(xor_bytes + and_bytes).to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());

    for y in (0..size).rev() {
        for x in 0..size {
            let p = pixels[y * size + x];
            let b = (p & 0xFF) as u8;
            let g = ((p >> 8) & 0xFF) as u8;
            let r = ((p >> 16) & 0xFF) as u8;
            let a = ((p >> 24) & 0xFF) as u8;
            dib.extend_from_slice(&[b, g, r, a]);
        }
    }

    dib.resize(dib.len() + and_bytes as usize, 0u8);
    dib
}

fn ensure_ico_file(ico_path: &Path) {
    if ico_path.exists() {
        return;
    }
    let sizes = [16usize, 32, 48, 64];
    let images: Vec<Vec<u8>> = sizes.iter().map(|&sz| render_icon_bgra(sz)).collect();

    let mut ico = Vec::new();
    // ICONDIR
    ico.extend_from_slice(&0u16.to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes()); // type = 1 (ICO)
    ico.extend_from_slice(&(sizes.len() as u16).to_le_bytes());

    let mut offset = 6 + (sizes.len() * 16);
    for (i, &sz) in sizes.iter().enumerate() {
        let data_len = images[i].len();
        ico.push(if sz >= 256 { 0 } else { sz as u8 });
        ico.push(if sz >= 256 { 0 } else { sz as u8 });
        ico.push(0); // palette
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // color planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bpp
        ico.extend_from_slice(&(data_len as u32).to_le_bytes());
        ico.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += data_len;
    }

    for img in &images {
        ico.extend_from_slice(img);
    }

    let _ = fs::write(ico_path, ico);
}

fn find_msvc_rc() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    // Scan standard Windows Kits path on GitHub Actions / Visual Studio machines
    let kits_root = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(kits_root) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        versions.reverse();
        for ver in versions {
            let candidate = ver.join("x64").join("rc.exe");
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=assets/BTReceiver.ico");

    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets_dir = manifest_dir.join("assets");
    let ico_path = assets_dir.join("BTReceiver.ico");
    ensure_ico_file(&ico_path);

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_env == "msvc" {
        let res_out = out_dir.join("app.res");
        let compiled = if let Some(rc_bin) = find_msvc_rc() {
            Command::new(rc_bin)
                .current_dir(&assets_dir)
                .args(["/nologo", "/fo"])
                .arg(&res_out)
                .arg("app.rc")
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        } else {
            Command::new("llvm-rc")
                .current_dir(&assets_dir)
                .arg("/FO")
                .arg(&res_out)
                .arg("app.rc")
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        };

        if compiled && res_out.exists() {
            println!("cargo:rustc-link-arg-bins={}", res_out.display());
        }
    } else {
        // GNU / GNULLVM target
        let obj_out = out_dir.join("app_res.o");
        let windres_ok = ["windres", "x86_64-w64-mingw32-windres"]
            .iter()
            .any(|tool| {
                Command::new(tool)
                    .current_dir(&assets_dir)
                    .arg("-i")
                    .arg("app.rc")
                    .arg("-O")
                    .arg("coff")
                    .arg("-o")
                    .arg(&obj_out)
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false)
            });

        if windres_ok && obj_out.exists() {
            println!("cargo:rustc-link-arg-bins={}", obj_out.display());
        }
    }
}
