use cosmic_text::{
    Attrs, Buffer, Color, Ellipsize, EllipsizeHeightLimit, FontSystem, Metrics, Shaping,
    SwashCache, Weight, Wrap,
};
use roxmltree::{Document, Node};

use crate::model::{Card, Row, Slot};

const GOLD: Color = Color::rgb(217, 180, 90);
const TEXT: Color = Color::rgb(238, 241, 246);
const INK: Color = Color::rgba(9, 11, 16, 219);

pub(crate) struct Renderer {
    fonts: FontSystem,
    glyphs: SwashCache,
}

pub(crate) struct Image {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}

impl Renderer {
    pub fn new() -> Self {
        let mut fonts = FontSystem::new();
        // Prefer widely installed fonts, but work with any font on the machine.
        let db = fonts.db_mut();
        if let Some(family) = ["Inter", "Noto Sans", "DejaVu Sans", "Liberation Sans"]
            .into_iter()
            .find(|&family| {
                db.faces()
                    .any(|f| f.families.iter().any(|(name, _)| name == family))
            })
        {
            db.set_sans_serif_family(family);
        }
        Self {
            fonts,
            glyphs: SwashCache::new(),
        }
    }

    pub fn draw(&mut self, card: &Card, slot: Slot, height: i32, scale: i32) -> Image {
        let k = (height * scale) as f32 / 1080.;
        let px = |base: f32| (base * k).round().max(1.) as i32;
        let padding = px(14.).min(slot.max_width * scale / 5);
        let inner = (slot.max_width * scale - 2 * padding).max(1);
        let line = px(21.);
        let heading = Attrs::new().weight(Weight::BOLD).color(GOLD);
        let mut text = Vec::new();
        let mut y = px(8.);
        let mut width = 0;
        if !card.title.is_empty() {
            let title = self.layout(
                [(card.title.as_str(), heading.clone())],
                px(15.),
                line,
                inner,
                1,
            );
            width = title.width;
            text.push((0, y, title));
            y += line + px(3.);
        }

        let labels: Vec<_> = card
            .rows
            .iter()
            .map(|row| {
                self.layout(
                    [(row.label.as_str(), heading.clone())],
                    px(14.5),
                    line,
                    inner / 3,
                    1,
                )
            })
            .collect();
        let key_width = labels.iter().map(|label| label.width).max().unwrap_or(0);
        let value_x = if key_width > 0 {
            key_width + px(14.).min(inner / 6)
        } else {
            0
        };
        for (row, label) in card.rows.iter().zip(labels) {
            let xml = format!("<row>{}</row>", row.markup);
            let document = Document::parse(&xml)
                .ok()
                .filter(|_| !row.markup.is_empty());
            let value = self.layout(
                spans(row, document.as_ref()),
                px(18.),
                line,
                inner - value_x,
                slot.lines,
            );
            width = width.max(value_x + value.width);
            let next_y = y + value.lines.max(1) * line + px(3.);
            text.push((0, y, label));
            text.push((value_x, y, value));
            y = next_y;
        }

        // Size in whole surface units, with a backing buffer at the output's integer scale.
        let width = round_up(
            (width + 2 * padding).clamp(1, slot.max_width * scale),
            scale,
        );
        let height = round_up(y + px(5.), scale);
        let mut image = Image {
            width,
            height,
            pixels: vec![0; (width * height * 4) as usize],
        };
        for (y, row) in image
            .pixels
            .chunks_exact_mut((width * 4) as usize)
            .enumerate()
        {
            let color = if y < px(2.) as usize { GOLD } else { INK };
            let argb = over(0, color).to_ne_bytes();
            for pixel in row.chunks_exact_mut(4) {
                pixel.copy_from_slice(&argb);
            }
        }
        for (x, y, mut layout) in text {
            layout.buffer.draw(
                &mut self.fonts,
                &mut self.glyphs,
                TEXT,
                |gx, gy, w, h, color| {
                    for dy in 0..h as i32 {
                        for dx in 0..w as i32 {
                            image.blend(padding + x + gx + dx, y + gy + dy, color);
                        }
                    }
                },
            );
        }
        image
    }

    fn layout<'a>(
        &mut self,
        spans: impl IntoIterator<Item = (&'a str, Attrs<'a>)>,
        size: i32,
        line: i32,
        width: i32,
        lines: usize,
    ) -> Text {
        let mut buffer = Buffer::new_empty(Metrics::new(size as f32, line as f32));
        buffer.set_size(Some(width.max(1) as f32), None);
        buffer.set_wrap(if lines == 1 {
            Wrap::None
        } else {
            Wrap::WordOrGlyph
        });
        buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(lines)));
        buffer.set_rich_text(spans, &Attrs::new(), Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let (lines, width) = buffer.layout_runs().fold((0, 0), |(lines, width), run| {
            (lines + 1, width.max(run.line_w.ceil() as i32))
        });
        Text {
            buffer,
            width,
            lines,
        }
    }
}

struct Text {
    buffer: Buffer,
    width: i32,
    lines: i32,
}

fn round_up(value: i32, unit: i32) -> i32 {
    ((value + unit - 1) / unit) * unit
}

fn spans<'a>(row: &'a Row, document: Option<&'a Document<'_>>) -> Vec<(&'a str, Attrs<'static>)> {
    let Some(document) = document else {
        return vec![(&row.text, Attrs::new())];
    };
    document
        .descendants()
        .filter(Node::is_text)
        .filter_map(|node| {
            let mut attrs = Attrs::new();
            if node.ancestors().any(|n| n.has_tag_name("b")) {
                attrs = attrs.weight(Weight::BOLD);
            }
            if let Some(rgb) = node
                .ancestors()
                .filter(|n| n.has_tag_name("span"))
                .filter_map(|n| n.attribute("foreground").and_then(|v| v.strip_prefix('#')))
                .find_map(|v| {
                    (v.len() == 6)
                        .then(|| u32::from_str_radix(v, 16).ok())
                        .flatten()
                })
            {
                attrs = attrs.color(Color::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8));
            }
            Some((node.text()?, attrs))
        })
        .collect()
}

impl Image {
    fn blend(&mut self, x: i32, y: i32, color: Color) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let offset = ((y * self.width + x) * 4) as usize;
        let pixel = &mut self.pixels[offset..offset + 4];
        let argb = u32::from_ne_bytes((*pixel).try_into().unwrap());
        pixel.copy_from_slice(&over(argb, color).to_ne_bytes());
    }
}

// wl_shm ARGB8888 stores native-endian, premultiplied pixels.
fn over(dst: u32, src: Color) -> u32 {
    let (r, g, b, a) = src.as_rgba_tuple();
    let alpha = u32::from(a);
    let blend = |channel: u8, shift: u32| -> u32 {
        (u32::from(channel) * alpha + ((dst >> shift) & 255u32) * (255 - alpha) + 127) / 255
    };
    (blend(255, 24) << 24) | (blend(r, 16) << 16) | (blend(g, 8) << 8) | blend(b, 0)
}
