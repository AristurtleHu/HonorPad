//! 程序图标：纯代码画一个触控板图案（圆角矩形 + 底部三颗圆点）。
//!
//! 以 64 单位坐标系的 SDF 描述，任意分辨率按像素覆盖度抗锯齿渲染；
//! 同时供窗口图标、托盘图标和 exe 资源使用（build.rs 生成多尺寸 .ico 时复用这里的画法）。

/// 按 SDF 覆盖度采样：`d` 为有向距离（负值在形状内部），返回 0..=1 的抗锯齿覆盖率。
fn coverage(d: f32, scale: f32) -> f32 {
    (0.5 - d * scale).clamp(0.0, 1.0)
}

fn rounded_rect_sdf(px: f32, py: f32, left: f32, top: f32, right: f32, bottom: f32, radius: f32) -> f32 {
    let (cx, cy) = ((left + right) / 2.0, (top + bottom) / 2.0);
    let (half_w, half_h) = ((right - left) / 2.0, (bottom - top) / 2.0);
    let qx = (px - cx).abs() - (half_w - radius);
    let qy = (py - cy).abs() - (half_h - radius);
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius
}

fn blend(dst: &mut [u8], src: [u8; 4], alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let inv = 1.0 - a;
    for i in 0..4 {
        dst[i] = (src[i] as f32 * a + dst[i] as f32 * inv).round() as u8;
    }
}

/// 返回 `size`×`size` 的 RGBA 像素（非预乘）。
pub fn render_rgba(size: u32) -> Vec<u8> {
    let size = size.max(1);
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let scale = size as f32 / 64.0;

    // 64 单位坐标系下的几何参数。
    let (left, top, right, bottom, radius) = (5.0f32, 12.0f32, 59.0f32, 52.0f32, 9.5f32);
    let border_w = 1.5f32;
    let dots = [(18.0f32, 40.5f32), (32.0, 40.5), (46.0, 40.5)];
    let dot_r = 3.2f32;

    for y in 0..size {
        for x in 0..size {
            let px = (x as f32 + 0.5) / scale;
            let py = (y as f32 + 0.5) / scale;
            let mut out = [0u8; 4];

            // 触控板表面：上浅下深的蓝紫色渐变。
            let d = rounded_rect_sdf(px, py, left, top, right, bottom, radius);
            let body = coverage(d, scale);
            if body > 0.0 {
                let t = ((py - top) / (bottom - top)).clamp(0.0, 1.0);
                let fill = [
                    (116.0 - 44.0 * t) as u8,
                    (146.0 - 54.0 * t) as u8,
                    (248.0 - 46.0 * t) as u8,
                    255,
                ];
                blend(&mut out, fill, body);
            }

            // 顶部高光边：内侧 1.5 单位宽的浅色描边。
            let border = coverage(d, scale) - coverage(d + border_w, scale);
            if border > 0.0 {
                blend(&mut out, [226, 234, 255, 255], border * 0.85);
            }

            // 底部三颗「按键」白点。
            for &(dx, dy) in &dots {
                let dist = ((px - dx).powi(2) + (py - dy).powi(2)).sqrt() - dot_r;
                let dot = coverage(dist, scale);
                if dot > 0.0 {
                    blend(&mut out, [255, 255, 255, 255], dot);
                }
            }

            let i = ((y * size + x) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&out);
        }
    }
    rgba
}

fn encode_png(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, size, size);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(rgba).expect("png data");
    }
    png_bytes
}

/// 生成多尺寸 ICO（内嵌 PNG），给 build.rs 写 exe 图标用。
/// Windows 会按场景（资源管理器 16/32/48/256、任务栏等）挑最合适的一档，避免缩放发糊。
#[allow(dead_code)]
pub fn ico_bytes() -> Vec<u8> {
    const SIZES: [u32; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];
    let images: Vec<(u32, Vec<u8>)> = SIZES
        .iter()
        .map(|&size| (size, encode_png(size, &render_rgba(size))))
        .collect();

    let mut ico = Vec::new();
    let count = images.len() as u16;
    // ICONDIR
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    ico.extend_from_slice(&count.to_le_bytes());
    // ICONDIRENTRY × count
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, png_bytes) in &images {
        ico.push(if *size >= 256 { 0 } else { *size as u8 }); // 0 表示 256
        ico.push(if *size >= 256 { 0 } else { *size as u8 });
        ico.push(0); // color count
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bit count
        ico.extend_from_slice(&(png_bytes.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += png_bytes.len() as u32;
    }
    for (_, png_bytes) in &images {
        ico.extend_from_slice(png_bytes);
    }
    ico
}
