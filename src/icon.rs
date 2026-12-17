use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, GetDC, ReleaseDC,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

/// Tạo icon 32x32 tối giản kiểu biểu tượng hệ thống Windows (không màu mè gradient):
/// - Ký hiệu Bluetooth nét mảnh trên nền xám than trung tính (hoặc viền mảnh)
/// - Chấm tròn xanh nhỏ gọn ở góc dưới phải khi đang kết nối
pub fn create_status_icon(connected: bool) -> HICON {
    const SIZE: usize = 32;
    let mut pixels = [0u32; SIZE * SIZE];

    // Nền tròn/vuông bo nhẹ màu xám đậm trung tính để luôn nổi bật trên cả Taskbar sáng và tối
    let bg_r = 42u32;
    let bg_g = 42u32;
    let bg_b = 45u32;

    let center = 15.5f32;
    let half = 13.0f32;
    let radius = 5.0f32;

    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32;
            let fy = y as f32;
            let dx = (fx - center).abs() - (half - radius);
            let dy = (fy - center).abs() - (half - radius);
            let dist = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt()
                + dx.min(0.0).max(dy.min(0.0))
                - radius;

            let alpha = (0.5 - dist).clamp(0.0, 1.0);
            if alpha > 0.0 {
                // Viền 1px tinh tế
                let border_t = (1.2 - dist.abs()).clamp(0.0, 1.0) * 0.22;
                let r = (bg_r as f32 + 90.0 * border_t).min(255.0) as u32;
                let g = (bg_g as f32 + 90.0 * border_t).min(255.0) as u32;
                let b = (bg_b as f32 + 95.0 * border_t).min(255.0) as u32;
                let a = (alpha * 255.0) as u32;
                pixels[y * SIZE + x] = (a << 24) | (r << 16) | (g << 8) | b;
            }
        }
    }

    let blend_pixel = |pixels: &mut [u32; SIZE * SIZE], px: usize, py: usize, sr: f32, sg: f32, sb: f32, cov: f32| {
        let dst = pixels[py * SIZE + px];
        let da = ((dst >> 24) & 0xFF) as f32 / 255.0;
        let dr = ((dst >> 16) & 0xFF) as f32;
        let dg = ((dst >> 8) & 0xFF) as f32;
        let db = (dst & 0xFF) as f32;

        let nr = (sr * cov + dr * (1.0 - cov)).clamp(0.0, 255.0) as u32;
        let ng = (sg * cov + dg * (1.0 - cov)).clamp(0.0, 255.0) as u32;
        let nb = (sb * cov + db * (1.0 - cov)).clamp(0.0, 255.0) as u32;
        let na = ((cov + da * (1.0 - cov)).clamp(0.0, 1.0) * 255.0) as u32;
        pixels[py * SIZE + px] = (na << 24) | (nr << 16) | (ng << 8) | nb;
    };

    let mut draw_line = |x0: f32, y0: f32, x1: f32, y1: f32, thickness: f32| {
        let min_x = (x0.min(x1) - thickness - 1.5).floor().max(0.0) as usize;
        let max_x = (x0.max(x1) + thickness + 1.5).ceil().min((SIZE - 1) as f32) as usize;
        let min_y = (y0.min(y1) - thickness - 1.5).floor().max(0.0) as usize;
        let max_y = (y0.max(y1) + thickness + 1.5).ceil().min((SIZE - 1) as f32) as usize;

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
                let cov = (thickness + 0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let fg = if connected { 250.0 } else { 210.0 };
                    blend_pixel(&mut pixels, px, py, fg, fg, fg, cov);
                }
            }
        }
    };

    // Ký hiệu Bluetooth cân chính giữa
    let bx = 15.0f32;
    let th = 1.15f32;
    draw_line(bx, 7.5, bx, 23.5, th);
    draw_line(bx, 7.5, bx + 4.8, 11.8, th);
    draw_line(bx + 4.8, 11.8, bx - 4.4, 19.5, th);
    draw_line(bx, 23.5, bx + 4.8, 19.2, th);
    draw_line(bx + 4.8, 19.2, bx - 4.4, 11.5, th);

    // Chấm báo hiệu nhỏ ở góc dưới bên phải khi đang kết nối
    if connected {
        let cx = 24.5f32;
        let cy = 24.5f32;
        let outer_r = 4.6f32;
        let inner_r = 3.3f32;
        for py in 18..SIZE {
            for px in 18..SIZE {
                let d = ((px as f32 - cx).powi(2) + (py as f32 - cy).powi(2)).sqrt();
                let ring_cov = (outer_r + 0.5 - d).clamp(0.0, 1.0);
                if ring_cov > 0.0 {
                    blend_pixel(&mut pixels, px, py, 32.0, 32.0, 34.0, ring_cov);
                }
                let dot_cov = (inner_r + 0.5 - d).clamp(0.0, 1.0);
                if dot_cov > 0.0 {
                    blend_pixel(&mut pixels, px, py, 76.0, 195.0, 115.0, dot_cov);
                }
            }
        }
    }

    unsafe {
        let hdc = GetDC(None);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIZE as i32,
                biHeight: -(SIZE as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let hbm_color = match CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) {
            Ok(bmp) => bmp,
            Err(_) => {
                ReleaseDC(None, hdc);
                return HICON::default();
            }
        };

        if !bits_ptr.is_null() {
            std::ptr::copy_nonoverlapping(
                pixels.as_ptr() as *const u8,
                bits_ptr as *mut u8,
                SIZE * SIZE * 4,
            );
        }

        let mask_bytes = [0u8; (SIZE * SIZE) / 8];
        let hbm_mask = CreateBitmap(
            SIZE as i32,
            SIZE as i32,
            1,
            1,
            Some(mask_bytes.as_ptr() as *const _),
        );

        let icon_info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };

        let hicon = CreateIconIndirect(&icon_info).unwrap_or_default();

        let _ = DeleteObject(hbm_color);
        let _ = DeleteObject(hbm_mask);
        ReleaseDC(None, hdc);

        hicon
    }
}
