//! 程序图标：纯代码画一个 64×64 的触控板图案（圆角矩形 + 三个圆点），
//! 同时供窗口图标、托盘图标和 exe 资源使用（build.rs 生成 .ico 时复用这里的画法）。

/// 返回 RGBA 像素（非预乘，长度 64*64*4）。
pub fn render_rgba() -> Vec<u8> {
    const SIZE: usize = 64;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    let mut put = |x: usize, y: usize, c: [u8; 4]| {
        if x < SIZE && y < SIZE {
            let i = (y * SIZE + x) * 4;
            rgba[i..i + 4].copy_from_slice(&c);
        }
    };

    let (left, top, right, bottom, radius) = (6.0f32, 14.0f32, 58.0f32, 50.0f32, 8.0f32);
    let (cx, cy) = ((left + right) / 2.0, (top + bottom) / 2.0);
    let (half_w, half_h) = ((right - left) / 2.0, (bottom - top) / 2.0);

    for y in 0..SIZE {
        for x in 0..SIZE {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            // 圆角矩形 SDF
            let qx = (px - cx).abs() - (half_w - radius);
            let qy = (py - cy).abs() - (half_h - radius);
            let dist = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - radius;
            if dist <= 0.0 {
                // 表面：上浅下深的蓝紫色
                let t = (py - top) / (bottom - top);
                let r = (96.0 - 36.0 * t) as u8;
                let g = (126.0 - 46.0 * t) as u8;
                let b = (232.0 - 40.0 * t) as u8;
                put(x, y, [r, g, b, 255]);
            } else if dist <= 1.5 {
                put(x, y, [230, 236, 255, 255]);
            }
        }
    }
    // 底部三颗「按键」白点
    for i in 0..3 {
        let dot_x = 18.0 + i as f32 * 14.0;
        let dot_y = 40.0;
        for y in 0..SIZE {
            for x in 0..SIZE {
                let dx = x as f32 + 0.5 - dot_x;
                let dy = y as f32 + 0.5 - dot_y;
                if dx * dx + dy * dy <= 9.0 {
                    put(x, y, [255, 255, 255, 255]);
                }
            }
        }
    }
    rgba
}

/// 生成一个最小的 ICO 文件内容（内嵌 PNG），给 build.rs 写 exe 图标用。
#[allow(dead_code)]
pub fn ico_bytes() -> Vec<u8> {
    const SIZE: u32 = 64;
    let rgba = render_rgba();
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, SIZE, SIZE);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(&rgba).expect("png data");
    }

    let mut ico = Vec::new();
    // ICONDIR
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    ico.extend_from_slice(&1u16.to_le_bytes()); // count
    // ICONDIRENTRY
    ico.push(SIZE as u8); // width (0 = 256)
    ico.push(SIZE as u8); // height
    ico.push(0); // color count
    ico.push(0); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // planes
    ico.extend_from_slice(&32u16.to_le_bytes()); // bit count
    ico.extend_from_slice(&(png_bytes.len() as u32).to_le_bytes()); // bytes in resource
    ico.extend_from_slice(&22u32.to_le_bytes()); // image offset
    ico.extend_from_slice(&png_bytes);
    ico
}
