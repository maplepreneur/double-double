//! Embedded coffee-cup tray icons (ARGB32 for StatusNotifierItem).
//! On = full-colour red cup + white lid; Off = clear outline.

use std::sync::LazyLock;

use ksni::Icon;

const CUP_ON_PNG: &[u8] = include_bytes!("../assets/cup-on-32.png");
const CUP_OFF_PNG: &[u8] = include_bytes!("../assets/cup-off-32.png");
const CUP_ON_PNG_64: &[u8] = include_bytes!("../assets/cup-on-64.png");
const CUP_OFF_PNG_64: &[u8] = include_bytes!("../assets/cup-off-64.png");

fn png_to_argb_icon(png: &[u8]) -> Icon {
    let decoder = png::Decoder::new(std::io::Cursor::new(png));
    let mut reader = decoder.read_info().expect("valid cup png");
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).expect("decode cup png");
    let width = info.width as i32;
    let height = info.height as i32;

    let rgba = match info.color_type {
        png::ColorType::Rgba => buf[..info.buffer_size()].to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.buffer_size() / 3) * 4);
            for chunk in buf[..info.buffer_size()].chunks_exact(3) {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        other => panic!("unexpected png color type: {other:?}"),
    };

    let mut data = rgba;
    for pixel in data.chunks_exact_mut(4) {
        pixel.rotate_right(1); // RGBA → ARGB
    }

    Icon {
        width,
        height,
        data,
    }
}

fn load_pair(png_32: &[u8], png_64: &[u8]) -> Vec<Icon> {
    vec![png_to_argb_icon(png_32), png_to_argb_icon(png_64)]
}

static ICONS_ON: LazyLock<Vec<Icon>> =
    LazyLock::new(|| load_pair(CUP_ON_PNG, CUP_ON_PNG_64));
static ICONS_OFF: LazyLock<Vec<Icon>> =
    LazyLock::new(|| load_pair(CUP_OFF_PNG, CUP_OFF_PNG_64));

pub fn icons_for(enabled: bool) -> Vec<Icon> {
    if enabled {
        ICONS_ON.clone()
    } else {
        ICONS_OFF.clone()
    }
}
