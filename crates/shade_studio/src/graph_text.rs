use std::collections::HashMap;
use std::sync::Arc;

use bevy_egui::egui;
use egui::emath::TSTransform;
use egui::epaint::text::{FontsView, Galley, LayoutJob};
use egui::epaint::{Shape, TextShape};
use egui::layers::ShapeIdx;
use egui::Pos2;

const STEPS_PER_OCTAVE: f32 = 4.0;
const MIN_LEVEL: f32 = 0.125;
const MAX_LEVEL: f32 = 2.0;

fn raster_level(zoom: f32) -> f32 {
    if !zoom.is_finite() || zoom <= 0.0 {
        return 1.0;
    }
    let steps = (zoom.clamp(MIN_LEVEL, MAX_LEVEL).log2() * STEPS_PER_OCTAVE).round();
    (steps / STEPS_PER_OCTAVE).exp2()
}

#[derive(Clone, Copy, PartialEq)]
struct View {
    zoom: f32,
    level: f32,
}

#[derive(Clone)]
struct Entry {
    source: Arc<Galley>,
    view: View,
    result: Option<Arc<Galley>>,
    used: u64,
}

#[derive(Clone, Default)]
struct Cache {
    entries: HashMap<usize, Entry>,
    frame: u64,
}

impl Cache {
    fn sharpen(&mut self, fonts: &mut FontsView<'_>, galley: &Arc<Galley>, view: View) -> Option<Arc<Galley>> {
        let key = Arc::as_ptr(galley) as usize;
        if let Some(entry) = self.entries.get_mut(&key)
            && entry.view == view
            && Arc::ptr_eq(&entry.source, galley)
        {
            entry.used = self.frame;
            return entry.result.clone();
        }
        let result = rasterize(fonts, galley, view);
        self.entries.insert(key, Entry { source: galley.clone(), view, result: result.clone(), used: self.frame });
        result
    }

    fn prune(&mut self) {
        let frame = self.frame;
        self.entries.retain(|_, entry| entry.used == frame);
    }
}

fn rasterize(fonts: &mut FontsView<'_>, galley: &Arc<Galley>, view: View) -> Option<Arc<Galley>> {
    if galley.job.text.is_empty() {
        return None;
    }
    let pristine = fonts.layout_job((*galley.job).clone());
    if !Arc::ptr_eq(&pristine, galley) {
        return None;
    }
    let scaled = fonts.layout_job(scaled_job(&galley.job, view.level));
    Some(fit(scaled, view))
}

fn scaled_job(job: &LayoutJob, level: f32) -> LayoutJob {
    let mut job = job.clone();
    for section in &mut job.sections {
        section.leading_space *= level;
        let format = &mut section.format;
        format.font_id.size *= level;
        format.extra_letter_spacing *= level;
        format.line_height = format.line_height.map(|height| height * level);
        format.expand_bg *= level;
        format.underline.width *= level;
        format.strikethrough.width *= level;
    }
    if job.wrap.max_width.is_finite() {
        job.wrap.max_width *= level;
    }
    job.first_row_min_height *= level;
    job
}

fn fit(galley: Arc<Galley>, view: View) -> Arc<Galley> {
    let mut shape = TextShape::new(Pos2::ZERO, galley, egui::Color32::PLACEHOLDER);
    shape.transform(TSTransform::from_scaling(1.0 / view.zoom));
    shape.galley
}

fn collect(shape: &Shape, found: &mut Vec<Arc<Galley>>) {
    match shape {
        Shape::Text(text) if text.angle == 0.0 => found.push(text.galley.clone()),
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, found)),
        _ => {}
    }
}

fn replace(shape: &mut Shape, replacements: &mut impl Iterator<Item = Option<Arc<Galley>>>) {
    match shape {
        Shape::Text(text) if text.angle == 0.0 => {
            if let Some(Some(galley)) = replacements.next() {
                text.galley = galley;
            }
        }
        Shape::Vec(shapes) => shapes.iter_mut().for_each(|shape| replace(shape, replacements)),
        _ => {}
    }
}

pub fn sharpen(ctx: &egui::Context, layer: egui::LayerId) {
    let Some(transform) = ctx.layer_transform_to_global(layer) else {
        return;
    };
    let key = egui::Id::new(("graph_text", layer.id));
    let zoom = transform.scaling;
    if !zoom.is_finite() || zoom <= 0.0 || zoom == 1.0 {
        ctx.data_mut(|data| data.remove_temp::<Cache>(key));
        return;
    }
    let view = View { zoom, level: raster_level(zoom) };
    let galleys = ctx.graphics(|graphics| {
        let mut found = Vec::new();
        if let Some(list) = graphics.get(layer) {
            for clipped in list.all_entries() {
                collect(&clipped.shape, &mut found);
            }
        }
        found
    });
    if galleys.is_empty() {
        return;
    }
    let mut cache = ctx.data_mut(|data| data.remove_temp::<Cache>(key)).unwrap_or_default();
    cache.frame += 1;
    let replacements: Vec<Option<Arc<Galley>>> = ctx.fonts_mut(|fonts| galleys.iter().map(|galley| cache.sharpen(fonts, galley, view)).collect());
    cache.prune();
    ctx.data_mut(|data| data.insert_temp(key, cache));
    ctx.graphics_mut(|graphics| {
        let Some(list) = graphics.get_mut(layer) else {
            return;
        };
        let mut replacements = replacements.into_iter();
        for index in 0..list.next_idx().0 {
            list.mutate_shape(ShapeIdx(index), |clipped| replace(&mut clipped.shape, &mut replacements));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::text::{FontDefinitions, Fonts, TextOptions};

    fn levels() -> impl Iterator<Item = f32> {
        let low = (MIN_LEVEL.log2() * STEPS_PER_OCTAVE).round() as i32;
        let high = (MAX_LEVEL.log2() * STEPS_PER_OCTAVE).round() as i32;
        (low..=high).map(|step| (step as f32 / STEPS_PER_OCTAVE).exp2())
    }

    fn graph_words() -> Vec<String> {
        let mut words: Vec<String> = Vec::new();
        for spec in shade_core::sound::nodes::NODES {
            words.push(spec.name.to_string());
            words.extend(spec.inputs.iter().map(|port| port.name.to_string()));
            words.extend(spec.outputs.iter().map(|port| port.name.to_string()));
        }
        for spec in shade_core::voxel::terrain::nodes::NODES {
            words.push(spec.name.to_string());
            words.extend(spec.inputs.iter().map(|port| port.name.to_string()));
            words.extend(spec.outputs.iter().map(|port| port.name.to_string()));
        }
        words.push(String::from("0123456789.-+ ,:()[]#%"));
        words
    }

    #[test]
    fn levels_are_quantized_and_bounded() {
        let distinct: std::collections::BTreeSet<u32> = (0..4000).map(|step| raster_level(0.1 + step as f32 * 0.0005).to_bits()).collect();
        assert_eq!(distinct.len(), levels().count());
        assert_eq!(raster_level(1.0), 1.0);
        assert_eq!(raster_level(1.02), 1.0);
        assert!((raster_level(2.0) - 2.0).abs() < 1e-6);
        let tolerance = 2f32.powf(0.5 / STEPS_PER_OCTAVE) + 1e-4;
        for zoom in [0.15, 0.3, 0.66, 0.75, 1.3, 1.9] {
            let level = raster_level(zoom);
            assert!(level / zoom < tolerance && zoom / level < tolerance, "{zoom} -> {level}");
        }
    }

    #[test]
    fn every_zoom_level_fits_in_the_font_atlas() {
        let words = graph_words();
        for pixels_per_point in [1.0, 1.5, 2.0] {
            let mut fonts = Fonts::new(TextOptions::default(), FontDefinitions::default());
            for level in levels() {
                let mut view = fonts.with_pixels_per_point(pixels_per_point);
                for size in [9.0, 12.5, 15.0] {
                    for word in &words {
                        view.layout_job(LayoutJob::simple_singleline(word.clone(), egui::FontId::proportional(size * level), egui::Color32::WHITE));
                    }
                }
            }
            let fill = fonts.font_atlas_fill_ratio();
            assert!(fill < 0.7, "atlas {fill} full at {pixels_per_point} pixels per point");
        }
    }

    #[test]
    fn custom_fonts_fit_in_the_font_atlas_and_stay_sharp() {
        use crate::appearance::{FontChoice, FontSetting, font_definitions, load_font};
        let font = load_font(&FontChoice::NotoSans).expect("bundled font").expect("bundled font bytes");
        let words = graph_words();
        for size in [1.0, 1.25] {
            let setting = FontSetting { font: FontChoice::NotoSans, size };
            let mut fonts = Fonts::new(TextOptions::default(), font_definitions([&setting, &setting], [Some(&font), Some(&font)]));
            for level in levels() {
                let mut view = fonts.with_pixels_per_point(1.5);
                for text_size in [9.0, 12.5, 15.0] {
                    for word in &words {
                        view.layout_job(LayoutJob::simple_singleline(word.clone(), egui::FontId::proportional(text_size * level), egui::Color32::WHITE));
                    }
                }
            }
            let fill = fonts.font_atlas_fill_ratio();
            assert!(fill < 0.7, "atlas {fill} full with Noto Sans at {size}");
            let mut view = fonts.with_pixels_per_point(1.0);
            let galley = view.layout_job(LayoutJob::simple_singleline(String::from("Frequency 0.015"), egui::FontId::proportional(12.5), egui::Color32::WHITE));
            for zoom in [0.4, 0.75, 1.6] {
                let sharp = rasterize(&mut view, &galley, View { zoom, level: raster_level(zoom) }).expect("pristine galley");
                assert!((sharp.rect.width() - galley.rect.width()).abs() < galley.rect.width() * 0.1 + 1.0, "{size} at {zoom}: {} vs {}", sharp.rect.width(), galley.rect.width());
            }
        }
    }

    #[test]
    fn glyphs_land_on_whole_pixels_at_their_raster_size() {
        let mut fonts = Fonts::new(TextOptions::default(), FontDefinitions::default());
        for pixels_per_point in [1.0, 1.25, 2.0] {
            let mut view = fonts.with_pixels_per_point(pixels_per_point);
            let job = LayoutJob::simple_singleline(String::from("Frequency 0.015"), egui::FontId::proportional(12.5), egui::Color32::WHITE);
            let galley = view.layout_job(job.clone());
            for zoom in [0.2, 0.5, 0.66, 0.85, 1.37, 2.0] {
                let level = raster_level(zoom);
                let raster = view.layout_job(scaled_job(&job, level));
                let sharp = rasterize(&mut view, &galley, View { zoom, level }).expect("pristine galley");
                assert!((sharp.rect.width() - galley.rect.width()).abs() < galley.rect.width() * 0.1 + 1.0, "{zoom}: {} vs {}", sharp.rect.width(), galley.rect.width());
                for (placed, original) in sharp.rows.iter().zip(&raster.rows) {
                    let range = placed.row.visuals.glyph_vertex_range.clone();
                    assert_eq!(range, original.row.visuals.glyph_vertex_range);
                    for (quad, source) in placed.row.visuals.mesh.vertices[range.clone()].chunks_exact(4).zip(original.row.visuals.mesh.vertices[range].chunks_exact(4)) {
                        for (vertex, raw) in quad.iter().zip(source) {
                            let screen = (placed.pos.to_vec2() + vertex.pos.to_vec2()) * zoom * pixels_per_point;
                            assert!((screen.x - screen.x.round()).abs() < 0.01 && (screen.y - screen.y.round()).abs() < 0.01, "{zoom}: {screen:?}");
                            assert_eq!(vertex.uv, raw.uv);
                        }
                        let size = (quad[3].pos - quad[0].pos) * zoom;
                        let raw_size = source[3].pos - source[0].pos;
                        assert!((size - raw_size).length() < 0.01, "{zoom}: glyph drawn at {size:?}, rasterized at {raw_size:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn changed_galleys_are_left_alone() {
        let mut fonts = Fonts::new(TextOptions::default(), FontDefinitions::default());
        let mut view = fonts.with_pixels_per_point(1.0);
        let galley = view.layout_job(LayoutJob::simple_singleline(String::from("Selected"), egui::FontId::proportional(12.5), egui::Color32::WHITE));
        let mut selected = galley.clone();
        Arc::make_mut(&mut selected);
        assert!(rasterize(&mut view, &selected, View { zoom: 2.0, level: 2.0 }).is_none(), "galleys changed after layout (text selection) stay as they are");
        assert!(rasterize(&mut view, &galley, View { zoom: 2.0, level: 2.0 }).is_some());
    }

    #[test]
    fn aligned_text_keeps_its_anchor() {
        let mut fonts = Fonts::new(TextOptions::default(), FontDefinitions::default());
        let mut view = fonts.with_pixels_per_point(1.0);
        for halign in [egui::Align::Min, egui::Align::Center, egui::Align::Max] {
            let mut job = LayoutJob::simple_singleline(String::from("Normal"), egui::FontId::proportional(12.5), egui::Color32::WHITE);
            job.halign = halign;
            let galley = view.layout_job(job);
            for zoom in [0.4, 0.62, 1.15, 1.8] {
                let sharp = rasterize(&mut view, &galley, View { zoom, level: raster_level(zoom) }).expect("pristine galley");
                let anchor = |rect: egui::Rect| match halign {
                    egui::Align::Min => rect.left(),
                    egui::Align::Center => rect.center().x,
                    egui::Align::Max => rect.right(),
                };
                assert!((anchor(sharp.rect) - anchor(galley.rect)).abs() < 1.0, "{halign:?} at {zoom}: {:?} vs {:?}", sharp.rect, galley.rect);
            }
        }
    }
}
