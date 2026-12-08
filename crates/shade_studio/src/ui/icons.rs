use bevy_egui::egui::{self, Color32, Pos2, Rect, Shape, Stroke, StrokeKind};
use shade_core::enums::PartShape;
use shade_core::instance::{ClassHandle, Instance, Part};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    Stop,
    Save,
    Package,
    Target,
    Gear,
    Duplicate,
    Trash,
    Camera,
    Lock,
    Cursor,
    Move,
    Scale,
    Rotate,
    RotateHandle,
    Pivot,
    ResetPivot,
    Union,
    Separate,
    Folder,
    FolderOpen,
    SyncFolder,
    Block,
    Ball,
    Cylinder,
    Wedge,
    Material,
    Weld,
    Script,
    Module,
    Globe,
    Drive,
    Storage,
    Crate,
    Window,
    GameUi,
    Hourglass,
    Bulb,
    Speaker,
    Server,
    Antenna,
    Key,
    Image,
    Timer,
    Sky,
    Clock,
    Cloud,
    Fog,
    Film,
    Sliders,
    PointLight,
    SpotLight,
    SurfaceLight,
    PartLight,
    Game,
    Shared,
    File,
    Mesh,
    Model,
    ModelFile,
    Highlight,
    Animation,
    Rig,
    Animator,
    Bone,
    Memory,
    Input,
    Tween,
    Wire,
    Collision,
    ServerScripts,
    ModuleLibrary,
    GuiFrame,
    GuiText,
    GuiScroll,
    GuiBillboard,
    GuiSurface,
    GuiCanvas,
    GuiViewport,
    GuiVideo,
    GuiList,
    GuiGrid,
    GuiStroke,
    GuiCorner,
    GuiGradient,
    GuiPadding,
    GuiConstraint,
    GuiSink,
    Detector,
    Behaviour,
    ServerThread,
    Spawnable,
    Popup,
    Message,
    Database,
    Scenes,
    Plug,
    Tag,
    PhysicsObject,
    Selection,
    Plugin,
    Widget,
    Shadable,
    Voxels,
    VoxelChunk,
    VoxelGraph,
    Terrain,
    Wave,
    Blades,
    EditableMesh,
    EditableImage,
    SoundBlock,
    Trail,
    Generic,
    Extension,
    OverlapBox,
    Layer,
    PostVolume,
    OutlineEffect,
    CelEffect,
    PosterizeEffect,
    PixelateEffect,
    GradeEffect,
    BlurEffect,
    ShaderEffect,
    SarFolder,
    AssetReference,
}

struct Canvas<'a> {
    painter: &'a egui::Painter,
    rect: Rect,
    color: Color32,
}

impl Canvas<'_> {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.rect.min + egui::vec2(x, y) * (self.rect.width() / 16.0)
    }

    fn unit(&self) -> f32 {
        self.rect.width() / 16.0
    }

    fn stroke(&self, width: f32) -> Stroke {
        Stroke::new(width * self.unit(), self.color)
    }

    fn line(&self, points: &[(f32, f32)], width: f32) {
        let points: Vec<Pos2> = points.iter().map(|(x, y)| self.p(*x, *y)).collect();
        self.painter.add(Shape::line(points, self.stroke(width)));
    }

    fn closed(&self, points: &[(f32, f32)], width: f32) {
        let points: Vec<Pos2> = points.iter().map(|(x, y)| self.p(*x, *y)).collect();
        self.painter.add(Shape::closed_line(points, self.stroke(width)));
    }

    fn fill(&self, points: &[(f32, f32)], color: Color32) {
        let points: Vec<Pos2> = points.iter().map(|(x, y)| self.p(*x, *y)).collect();
        self.painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
    }

    fn circle(&self, x: f32, y: f32, radius: f32, width: f32) {
        self.painter.circle_stroke(self.p(x, y), radius * self.unit(), self.stroke(width));
    }

    fn disc(&self, x: f32, y: f32, radius: f32, color: Color32) {
        self.painter.circle_filled(self.p(x, y), radius * self.unit(), color);
    }

    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32, round: f32, width: f32) {
        let area = Rect::from_min_max(self.p(x0, y0), self.p(x1, y1));
        self.painter.rect_stroke(area, round * self.unit(), self.stroke(width), StrokeKind::Middle);
    }

    fn rect_fill(&self, x0: f32, y0: f32, x1: f32, y1: f32, round: f32, color: Color32) {
        let area = Rect::from_min_max(self.p(x0, y0), self.p(x1, y1));
        self.painter.rect_filled(area, round * self.unit(), color);
    }

    fn arc(&self, x: f32, y: f32, radius: f32, from: f32, to: f32, width: f32) {
        let steps = 24;
        let points: Vec<Pos2> = (0..=steps)
            .map(|step| {
                let angle = (from + (to - from) * step as f32 / steps as f32).to_radians();
                self.p(x + radius * angle.cos(), y + radius * angle.sin())
            })
            .collect();
        self.painter.add(Shape::line(points, self.stroke(width)));
    }

    fn arrow_head(&self, tip: (f32, f32), direction: (f32, f32), size: f32) {
        let length = (direction.0 * direction.0 + direction.1 * direction.1).sqrt().max(1e-3);
        let (dx, dy) = (direction.0 / length, direction.1 / length);
        let base = (tip.0 - dx * size, tip.1 - dy * size);
        let side = (-dy * size * 0.6, dx * size * 0.6);
        self.fill(&[tip, (base.0 + side.0, base.1 + side.1), (base.0 - side.0, base.1 - side.1)], self.color);
    }
}

fn shade(color: Color32, amount: f32) -> Color32 {
    let scale = |channel: u8| (channel as f32 * amount).clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(scale(color.r()), scale(color.g()), scale(color.b()), color.a())
}

pub fn tint(icon: Icon) -> Option<Color32> {
    Some(match icon {
        Icon::Block | Icon::Ball | Icon::Cylinder | Icon::Wedge => Color32::from_rgb(150, 160, 175),
        Icon::Union => Color32::from_rgb(178, 132, 232),
        Icon::Folder | Icon::FolderOpen | Icon::SyncFolder => Color32::from_rgb(232, 186, 82),
        Icon::Script => Color32::from_rgb(98, 160, 240),
        Icon::Module | Icon::ModuleLibrary => Color32::from_rgb(170, 120, 236),
        Icon::ServerScripts => Color32::from_rgb(238, 142, 86),
        Icon::Camera => Color32::from_rgb(196, 200, 210),
        Icon::Material => Color32::from_rgb(232, 120, 160),
        Icon::Weld => Color32::from_rgb(170, 176, 186),
        Icon::Globe => Color32::from_rgb(90, 190, 140),
        Icon::Bulb | Icon::PointLight | Icon::SpotLight | Icon::SurfaceLight | Icon::PartLight => Color32::from_rgb(250, 208, 80),
        Icon::Sky | Icon::Cloud | Icon::Fog => Color32::from_rgb(130, 190, 245),
        Icon::Clock | Icon::Timer => Color32::from_rgb(240, 170, 90),
        Icon::Film | Icon::Sliders => Color32::from_rgb(210, 140, 240),
        Icon::Server | Icon::Antenna | Icon::Key => Color32::from_rgb(110, 200, 210),
        Icon::Drive | Icon::Storage | Icon::Image | Icon::File => Color32::from_rgb(160, 180, 205),
        Icon::Crate => Color32::from_rgb(214, 164, 104),
        Icon::Window | Icon::Speaker | Icon::Gear | Icon::Game | Icon::Shared | Icon::Input => Color32::from_rgb(180, 188, 200),
        Icon::Mesh => Color32::from_rgb(150, 160, 175),
        Icon::Model | Icon::ModelFile => Color32::from_rgb(120, 196, 232),
        Icon::Highlight => Color32::from_rgb(255, 204, 70),
        Icon::OverlapBox | Icon::Layer => Color32::from_rgb(244, 160, 72),
        Icon::Animation | Icon::Rig | Icon::Animator | Icon::Bone => Color32::from_rgb(242, 148, 120),
        Icon::Memory => Color32::from_rgb(140, 210, 160),
        Icon::Tween => Color32::from_rgb(210, 140, 240),
        Icon::Wire => Color32::from_rgb(120, 220, 200),
        Icon::Trail => Color32::from_rgb(255, 150, 90),
        Icon::GuiFrame | Icon::GuiText | Icon::GuiScroll | Icon::GuiBillboard | Icon::GuiSurface | Icon::GuiCanvas | Icon::GuiViewport | Icon::GuiVideo => {
            Color32::from_rgb(120, 200, 150)
        }
        Icon::GuiList | Icon::GuiGrid | Icon::GuiStroke | Icon::GuiCorner | Icon::GuiGradient | Icon::GuiPadding | Icon::GuiConstraint => {
            Color32::from_rgb(160, 210, 120)
        }
        Icon::GuiSink | Icon::Detector => Color32::from_rgb(250, 180, 90),
        Icon::Behaviour => Color32::from_rgb(90, 200, 170),
        Icon::ServerThread => Color32::from_rgb(238, 142, 86),
        Icon::Spawnable => Color32::from_rgb(240, 120, 150),
        Icon::Popup | Icon::Widget => Color32::from_rgb(180, 188, 200),
        Icon::Message | Icon::Plug => Color32::from_rgb(110, 200, 210),
        Icon::Database => Color32::from_rgb(120, 190, 240),
        Icon::Scenes => Color32::from_rgb(210, 140, 240),
        Icon::Tag => Color32::from_rgb(250, 190, 90),
        Icon::PhysicsObject => Color32::from_rgb(170, 176, 186),
        Icon::Selection => Color32::from_rgb(98, 160, 240),
        Icon::Plugin => Color32::from_rgb(240, 160, 90),
        Icon::Shadable => Color32::from_rgb(232, 120, 160),
        Icon::Voxels | Icon::VoxelChunk | Icon::VoxelGraph => Color32::from_rgb(140, 190, 110),
        Icon::Terrain => Color32::from_rgb(150, 196, 120),
        Icon::Wave => Color32::from_rgb(100, 180, 240),
        Icon::Blades => Color32::from_rgb(130, 200, 90),
        Icon::EditableMesh => Color32::from_rgb(150, 160, 175),
        Icon::EditableImage => Color32::from_rgb(160, 180, 205),
        Icon::SoundBlock => Color32::from_rgb(214, 150, 110),
        Icon::PostVolume => Color32::from_rgb(210, 140, 240),
        Icon::SarFolder => Color32::from_rgb(150, 204, 112),
        Icon::AssetReference => Color32::from_rgb(160, 180, 205),
        Icon::OutlineEffect | Icon::CelEffect | Icon::PosterizeEffect | Icon::PixelateEffect | Icon::GradeEffect | Icon::BlurEffect | Icon::ShaderEffect => {
            Color32::from_rgb(196, 150, 245)
        }
        _ => return None,
    })
}

pub fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = Canvas { painter, rect, color };
    match icon {
        Icon::Play => c.fill(&[(4.0, 2.5), (13.5, 8.0), (4.0, 13.5)], color),
        Icon::Stop => c.rect_fill(3.5, 3.5, 12.5, 12.5, 1.5, color),
        Icon::Save => {
            c.closed(&[(2.5, 2.5), (11.5, 2.5), (13.5, 4.5), (13.5, 13.5), (2.5, 13.5)], 1.3);
            c.rect(5.0, 2.5, 10.5, 6.0, 0.3, 1.2);
            c.rect(4.5, 9.0, 11.5, 13.5, 0.3, 1.2);
        }
        Icon::Package => {
            c.closed(&[(8.0, 1.5), (14.0, 4.5), (14.0, 11.5), (8.0, 14.5), (2.0, 11.5), (2.0, 4.5)], 1.3);
            c.line(&[(2.0, 4.5), (8.0, 7.5), (14.0, 4.5)], 1.3);
            c.line(&[(8.0, 7.5), (8.0, 14.5)], 1.3);
        }
        Icon::Target => {
            c.circle(8.0, 8.0, 6.0, 1.3);
            c.circle(8.0, 8.0, 3.0, 1.3);
            c.disc(8.0, 8.0, 1.0, color);
        }
        Icon::Gear => {
            for tooth in 0..8 {
                let angle = (tooth as f32 * 45.0f32).to_radians();
                c.line(&[(8.0 + 5.0 * angle.cos(), 8.0 + 5.0 * angle.sin()), (8.0 + 7.0 * angle.cos(), 8.0 + 7.0 * angle.sin())], 2.2);
            }
            c.circle(8.0, 8.0, 4.6, 1.6);
            c.circle(8.0, 8.0, 1.8, 1.3);
        }
        Icon::Duplicate => {
            c.rect(2.5, 5.0, 10.5, 13.5, 1.0, 1.3);
            c.line(&[(5.5, 2.5), (13.5, 2.5), (13.5, 10.5)], 1.3);
        }
        Icon::Trash => {
            c.line(&[(2.5, 4.0), (13.5, 4.0)], 1.4);
            c.line(&[(6.0, 4.0), (6.5, 2.0), (9.5, 2.0), (10.0, 4.0)], 1.2);
            c.closed(&[(3.8, 4.0), (12.2, 4.0), (11.3, 14.0), (4.7, 14.0)], 1.3);
            c.line(&[(6.5, 6.5), (6.8, 11.5)], 1.1);
            c.line(&[(9.5, 6.5), (9.2, 11.5)], 1.1);
        }
        Icon::Camera => {
            c.rect_fill(1.5, 5.0, 11.0, 12.5, 1.5, color);
            c.fill(&[(11.0, 7.5), (14.5, 5.5), (14.5, 12.0), (11.0, 10.0)], color);
            c.disc(4.0, 3.5, 1.8, color);
            c.disc(8.5, 3.5, 1.8, color);
        }
        Icon::Lock => {
            c.rect_fill(3.0, 7.0, 13.0, 14.0, 1.5, color);
            c.arc(8.0, 7.0, 3.2, 180.0, 360.0, 1.5);
        }
        Icon::Cursor => {
            c.fill(&[(3.5, 1.5), (12.5, 9.5), (8.0, 9.8), (5.6, 14.0)], color);
            c.fill(&[(3.5, 1.5), (5.6, 14.0), (3.5, 13.0)], color);
        }
        Icon::Move => {
            c.line(&[(8.0, 2.0), (8.0, 14.0)], 1.4);
            c.line(&[(2.0, 8.0), (14.0, 8.0)], 1.4);
            c.arrow_head((8.0, 1.0), (0.0, -1.0), 3.0);
            c.arrow_head((8.0, 15.0), (0.0, 1.0), 3.0);
            c.arrow_head((1.0, 8.0), (-1.0, 0.0), 3.0);
            c.arrow_head((15.0, 8.0), (1.0, 0.0), 3.0);
        }
        Icon::Scale => {
            c.rect(2.0, 6.0, 10.0, 14.0, 0.5, 1.3);
            c.line(&[(8.0, 8.0), (13.5, 2.5)], 1.4);
            c.arrow_head((14.5, 1.5), (1.0, -1.0), 3.5);
        }
        Icon::Rotate => {
            c.arc(8.0, 8.0, 5.5, -60.0, 220.0, 1.5);
            c.arrow_head((11.0, 3.0), (-1.0, -0.6), 3.5);
        }
        Icon::RotateHandle => {
            c.arc(8.0, 8.0, 5.0, 150.0, 395.0, 2.2);
            c.arrow_head((9.5, 14.6), (-0.57, 0.82), 4.5);
        }
        Icon::Pivot => {
            c.circle(8.0, 8.0, 3.0, 1.4);
            c.line(&[(8.0, 1.0), (8.0, 4.5)], 1.4);
            c.line(&[(8.0, 11.5), (8.0, 15.0)], 1.4);
            c.line(&[(1.0, 8.0), (4.5, 8.0)], 1.4);
            c.line(&[(11.5, 8.0), (15.0, 8.0)], 1.4);
        }
        Icon::ResetPivot => {
            c.circle(8.0, 8.0, 5.5, 1.3);
            c.disc(8.0, 8.0, 2.0, color);
            c.arrow_head((13.5, 8.0), (0.0, 1.0), 3.0);
        }
        Icon::Union => {
            c.rect_fill(2.0, 2.0, 10.0, 10.0, 1.0, shade(color, 0.85));
            c.rect_fill(6.0, 6.0, 14.0, 14.0, 1.0, color);
        }
        Icon::ServerScripts => {
            c.fill(&[(2.0, 1.5), (8.5, 1.5), (11.0, 4.0), (11.0, 13.0), (2.0, 13.0)], shade(color, 0.35));
            c.closed(&[(2.0, 1.5), (8.5, 1.5), (11.0, 4.0), (11.0, 13.0), (2.0, 13.0)], 1.2);
            for y in [5.5, 8.0] {
                c.line(&[(4.0, y), (9.0, y)], 1.1);
            }
            c.rect_fill(8.5, 9.0, 15.0, 11.8, 0.6, color);
            c.rect_fill(8.5, 12.4, 15.0, 15.2, 0.6, color);
            c.disc(13.6, 10.4, 0.6, shade(color, 0.3));
            c.disc(13.6, 13.8, 0.6, shade(color, 0.3));
        }
        Icon::ModuleLibrary => {
            c.rect_fill(1.5, 4.0, 5.0, 14.5, 0.8, shade(color, 0.75));
            c.rect_fill(6.0, 2.0, 9.5, 14.5, 0.8, color);
            c.fill(&[(10.2, 5.0), (13.0, 4.2), (15.2, 13.8), (12.4, 14.6)], shade(color, 0.6));
            c.line(&[(1.0, 15.0), (15.5, 15.0)], 1.1);
        }
        Icon::Collision => {
            c.rect(1.5, 4.5, 9.0, 12.0, 1.0, 1.3);
            c.rect_fill(7.0, 2.0, 14.5, 9.5, 1.0, shade(color, 0.85));
            c.line(&[(10.5, 11.0), (12.5, 13.5)], 1.2);
            c.line(&[(12.0, 10.5), (14.5, 12.0)], 1.2);
        }
        Icon::Separate => {
            c.rect(1.5, 1.5, 8.0, 8.0, 1.0, 1.3);
            c.rect(8.0, 8.0, 14.5, 14.5, 1.0, 1.3);
        }
        Icon::SyncFolder => {
            c.fill(&[(1.5, 3.5), (6.0, 3.5), (7.5, 5.0), (14.5, 5.0), (14.5, 13.0), (1.5, 13.0)], shade(color, 0.8));
            c.rect_fill(1.5, 6.5, 14.5, 13.0, 1.0, color);
            let dark = Color32::from_rgb(70, 50, 20);
            let arrows = Canvas { painter: c.painter, rect: c.rect, color: dark };
            arrows.arc(8.0, 9.8, 2.4, 200.0, 340.0, 1.2);
            arrows.arc(8.0, 9.8, 2.4, 20.0, 160.0, 1.2);
            arrows.arrow_head((10.3, 9.0), (0.3, 1.0), 1.4);
            arrows.arrow_head((5.7, 10.6), (-0.3, -1.0), 1.4);
        }
        Icon::Folder | Icon::FolderOpen => {
            c.fill(&[(1.5, 3.5), (6.0, 3.5), (7.5, 5.0), (14.5, 5.0), (14.5, 13.0), (1.5, 13.0)], shade(color, 0.8));
            if icon == Icon::FolderOpen {
                c.fill(&[(3.5, 7.0), (15.5, 7.0), (13.5, 13.0), (1.5, 13.0)], color);
            } else {
                c.rect_fill(1.5, 6.5, 14.5, 13.0, 1.0, color);
            }
        }
        Icon::Block => {
            c.fill(&[(8.0, 1.5), (14.0, 4.5), (8.0, 7.5), (2.0, 4.5)], shade(color, 1.25));
            c.fill(&[(2.0, 4.5), (8.0, 7.5), (8.0, 14.5), (2.0, 11.5)], shade(color, 0.85));
            c.fill(&[(8.0, 7.5), (14.0, 4.5), (14.0, 11.5), (8.0, 14.5)], shade(color, 0.6));
        }
        Icon::Ball => {
            c.disc(8.0, 8.0, 6.5, shade(color, 0.7));
            c.disc(7.0, 7.0, 5.0, color);
            c.disc(5.5, 5.5, 1.8, shade(color, 1.35));
        }
        Icon::Cylinder => {
            c.rect_fill(3.0, 4.0, 13.0, 12.0, 0.0, shade(color, 0.75));
            painter.add(Shape::ellipse_filled(c.p(8.0, 12.0), egui::vec2(5.0, 2.0) * c.unit(), shade(color, 0.75)));
            painter.add(Shape::ellipse_filled(c.p(8.0, 4.0), egui::vec2(5.0, 2.0) * c.unit(), shade(color, 1.2)));
        }
        Icon::Wedge => {
            c.fill(&[(2.0, 13.5), (14.0, 13.5), (14.0, 3.0)], shade(color, 0.7));
            c.fill(&[(2.0, 13.5), (14.0, 3.0), (11.0, 2.0)], shade(color, 1.2));
        }
        Icon::Material => {
            c.disc(8.0, 8.0, 6.5, shade(color, 0.35));
            c.disc(5.0, 6.0, 1.8, Color32::from_rgb(240, 90, 90));
            c.disc(8.5, 4.0, 1.8, Color32::from_rgb(250, 210, 80));
            c.disc(11.5, 7.0, 1.8, Color32::from_rgb(90, 200, 120));
            c.disc(9.0, 11.0, 1.8, Color32::from_rgb(90, 150, 250));
        }
        Icon::Weld => {
            c.rect(1.5, 5.5, 9.0, 10.5, 2.5, 1.5);
            c.rect(7.0, 5.5, 14.5, 10.5, 2.5, 1.5);
        }
        Icon::Script | Icon::Module | Icon::File => {
            c.fill(&[(3.0, 1.5), (10.0, 1.5), (13.0, 4.5), (13.0, 14.5), (3.0, 14.5)], shade(color, 0.35));
            c.closed(&[(3.0, 1.5), (10.0, 1.5), (13.0, 4.5), (13.0, 14.5), (3.0, 14.5)], 1.2);
            if icon == Icon::Module {
                c.line(&[(7.0, 6.0), (5.5, 9.0), (7.0, 12.0)], 1.3);
                c.line(&[(9.0, 6.0), (10.5, 9.0), (9.0, 12.0)], 1.3);
            } else if icon == Icon::Script {
                for y in [6.0, 8.5, 11.0] {
                    c.line(&[(5.5, y), (10.5, y)], 1.2);
                }
            }
        }
        Icon::Globe => {
            c.circle(8.0, 8.0, 6.3, 1.3);
            painter.add(Shape::ellipse_stroke(c.p(8.0, 8.0), egui::vec2(2.8, 6.3) * c.unit(), c.stroke(1.1)));
            c.line(&[(1.7, 8.0), (14.3, 8.0)], 1.1);
        }
        Icon::Drive | Icon::Storage => {
            c.rect(2.0, 2.5, 14.0, 7.5, 1.0, 1.3);
            c.rect(2.0, 8.5, 14.0, 13.5, 1.0, 1.3);
            c.disc(11.5, 5.0, 0.9, color);
            c.disc(11.5, 11.0, 0.9, color);
            if icon == Icon::Storage {
                c.line(&[(4.0, 5.0), (8.0, 5.0)], 1.2);
                c.line(&[(4.0, 11.0), (8.0, 11.0)], 1.2);
            }
        }
        Icon::Crate => {
            c.rect(2.5, 6.0, 13.5, 14.0, 1.0, 1.3);
            c.rect(1.5, 2.5, 14.5, 6.0, 0.8, 1.3);
            c.line(&[(6.0, 9.0), (10.0, 9.0)], 1.4);
        }
        Icon::Window => {
            c.rect(1.5, 2.5, 14.5, 13.5, 1.0, 1.3);
            c.line(&[(1.5, 5.5), (14.5, 5.5)], 1.2);
        }
        Icon::Hourglass => {
            c.line(&[(4.0, 2.5), (12.0, 2.5)], 1.3);
            c.line(&[(4.0, 13.5), (12.0, 13.5)], 1.3);
            c.line(&[(5.0, 2.5), (5.0, 4.5), (8.0, 8.0), (5.0, 11.5), (5.0, 13.5)], 1.2);
            c.line(&[(11.0, 2.5), (11.0, 4.5), (8.0, 8.0), (11.0, 11.5), (11.0, 13.5)], 1.2);
            c.rect_fill(6.2, 11.2, 9.8, 13.0, 0.4, shade(color, 0.7));
        }
        Icon::GameUi => {
            c.rect(1.5, 2.0, 14.5, 11.0, 1.2, 1.3);
            c.line(&[(8.0, 11.0), (8.0, 13.5)], 1.3);
            c.line(&[(5.0, 14.0), (11.0, 14.0)], 1.3);
            c.rect_fill(3.8, 4.3, 9.2, 8.7, 0.6, shade(color, 0.6));
            c.disc(11.6, 5.6, 1.0, color);
            c.disc(11.6, 8.0, 1.0, color);
        }
        Icon::Bulb | Icon::PointLight => {
            c.disc(8.0, 6.5, 4.5, color);
            c.rect_fill(6.0, 10.5, 10.0, 13.5, 0.8, shade(color, 0.6));
            if icon == Icon::PointLight {
                for ray in 0..6 {
                    let angle = (ray as f32 * 60.0 - 90.0f32).to_radians();
                    c.line(&[(8.0 + 5.8 * angle.cos(), 6.5 + 5.8 * angle.sin()), (8.0 + 7.4 * angle.cos(), 6.5 + 7.4 * angle.sin())], 1.1);
                }
            }
        }
        Icon::SpotLight => {
            c.fill(&[(3.0, 2.0), (7.0, 2.0), (6.0, 6.0), (4.0, 6.0)], color);
            c.fill(&[(4.0, 6.0), (6.0, 6.0), (14.0, 14.5), (1.0, 14.5)], shade(color, 0.55));
        }
        Icon::SurfaceLight => {
            c.rect_fill(2.0, 2.0, 14.0, 5.0, 0.8, color);
            for x in [4.0, 8.0, 12.0] {
                c.line(&[(x, 7.0), (x, 13.5)], 1.2);
            }
        }
        Icon::PartLight => {
            c.disc(8.0, 8.0, 7.0, shade(color, 0.35));
            c.fill(&[(8.0, 3.0), (12.5, 5.5), (8.0, 8.0), (3.5, 5.5)], shade(color, 1.2));
            c.fill(&[(3.5, 5.5), (8.0, 8.0), (8.0, 13.0), (3.5, 10.5)], color);
            c.fill(&[(8.0, 8.0), (12.5, 5.5), (12.5, 10.5), (8.0, 13.0)], shade(color, 0.75));
        }
        Icon::Speaker => {
            c.fill(&[(2.0, 6.0), (5.0, 6.0), (9.0, 2.5), (9.0, 13.5), (5.0, 10.0), (2.0, 10.0)], color);
            c.arc(9.0, 8.0, 3.0, -50.0, 50.0, 1.2);
            c.arc(9.0, 8.0, 5.5, -50.0, 50.0, 1.2);
        }
        Icon::SoundBlock => {
            c.fill(&[(1.0, 6.5), (3.0, 6.5), (6.0, 4.0), (6.0, 12.0), (3.0, 9.5), (1.0, 9.5)], shade(color, 0.85));
            c.arc(5.5, 8.0, 2.5, -45.0, 45.0, 1.1);
            let rows: [(f32, &[(f32, f32)]); 3] = [
                (1.5, &[(9.0, 11.75), (12.25, 15.0)]),
                (6.25, &[(9.0, 10.25), (10.75, 13.5), (14.0, 15.0)]),
                (11.0, &[(9.0, 11.75), (12.25, 15.0)]),
            ];
            for (y, bricks) in rows {
                for (x0, x1) in bricks {
                    c.rect_fill(*x0, y, *x1, y + 3.75, 0.4, color);
                }
            }
        }
        Icon::Server => {
            for y in [2.0, 6.5, 11.0] {
                c.rect(2.0, y, 14.0, y + 3.5, 0.8, 1.2);
                c.disc(11.5, y + 1.75, 0.8, color);
            }
        }
        Icon::Antenna => {
            c.line(&[(8.0, 6.0), (8.0, 14.5)], 1.4);
            c.disc(8.0, 5.5, 1.5, color);
            c.arc(8.0, 5.5, 3.5, 200.0, 340.0, 1.2);
            c.arc(8.0, 5.5, 6.0, 205.0, 335.0, 1.2);
        }
        Icon::Key => {
            c.circle(5.0, 8.0, 3.2, 1.4);
            c.line(&[(8.2, 8.0), (14.5, 8.0)], 1.4);
            c.line(&[(12.5, 8.0), (12.5, 11.0)], 1.4);
            c.line(&[(10.5, 8.0), (10.5, 10.5)], 1.4);
        }
        Icon::Image => {
            c.rect(1.5, 2.5, 14.5, 13.5, 1.0, 1.3);
            c.fill(&[(3.0, 12.0), (7.0, 7.0), (10.0, 10.0), (11.5, 8.5), (13.5, 12.0)], color);
            c.disc(11.0, 5.5, 1.3, color);
        }
        Icon::Timer | Icon::Clock => {
            c.circle(8.0, 8.5, 6.0, 1.4);
            c.line(&[(8.0, 8.5), (8.0, 5.0)], 1.4);
            c.line(&[(8.0, 8.5), (10.8, 10.0)], 1.4);
            if icon == Icon::Timer {
                c.line(&[(6.5, 1.0), (9.5, 1.0)], 1.4);
            }
        }
        Icon::Sky => {
            c.arc(8.0, 12.0, 6.5, 180.0, 360.0, 1.4);
            c.line(&[(1.0, 12.0), (15.0, 12.0)], 1.4);
            c.disc(8.0, 9.5, 2.2, Color32::from_rgb(250, 208, 80));
        }
        Icon::Cloud => {
            c.disc(5.5, 9.5, 3.2, color);
            c.disc(9.0, 7.5, 4.0, color);
            c.disc(12.0, 10.0, 2.8, color);
            c.rect_fill(3.0, 9.5, 13.5, 12.8, 1.5, color);
        }
        Icon::Fog => {
            for (y, x0, x1) in [(4.0, 3.0, 13.0), (7.0, 1.5, 11.5), (10.0, 4.5, 14.5), (13.0, 2.5, 12.0)] {
                c.line(&[(x0, y), (x1, y)], 1.5);
            }
        }
        Icon::Film => {
            c.rect(2.0, 2.0, 14.0, 14.0, 1.0, 1.3);
            c.line(&[(5.0, 2.0), (5.0, 14.0)], 1.1);
            c.line(&[(11.0, 2.0), (11.0, 14.0)], 1.1);
            for y in [4.5, 8.0, 11.5] {
                c.disc(3.5, y, 0.6, color);
                c.disc(12.5, y, 0.6, color);
            }
        }
        Icon::PostVolume => {
            c.rect(1.5, 1.5, 14.5, 14.5, 2.5, 1.3);
            c.fill(&[(4.0, 12.0), (12.0, 4.0), (12.0, 12.0)], shade(color, 0.6));
            c.rect(4.0, 4.0, 12.0, 12.0, 0.8, 1.2);
            c.line(&[(4.0, 12.0), (12.0, 4.0)], 1.0);
        }
        Icon::OutlineEffect => {
            c.circle(8.0, 8.0, 5.6, 2.2);
            c.disc(8.0, 8.0, 3.2, shade(color, 0.45));
        }
        Icon::CelEffect => {
            c.disc(8.0, 8.0, 6.2, shade(color, 0.4));
            c.disc(9.0, 7.0, 4.6, shade(color, 0.7));
            c.disc(10.0, 6.0, 2.6, color);
            c.circle(8.0, 8.0, 6.2, 1.1);
        }
        Icon::PosterizeEffect => {
            c.fill(&[(1.5, 14.5), (1.5, 11.0), (5.0, 11.0), (5.0, 14.5)], shade(color, 0.45));
            c.fill(&[(5.0, 14.5), (5.0, 7.5), (8.5, 7.5), (8.5, 14.5)], shade(color, 0.65));
            c.fill(&[(8.5, 14.5), (8.5, 4.5), (12.0, 4.5), (12.0, 14.5)], shade(color, 0.85));
            c.fill(&[(12.0, 14.5), (12.0, 1.5), (14.5, 1.5), (14.5, 14.5)], color);
        }
        Icon::PixelateEffect => {
            for (index, (x, y)) in [(2.0, 2.0), (8.0, 2.0), (2.0, 8.0), (8.0, 8.0)].into_iter().enumerate() {
                let amount = [1.0, 0.55, 0.7, 0.4][index];
                c.rect_fill(x, y, x + 5.6, y + 5.6, 0.6, shade(color, amount));
            }
        }
        Icon::GradeEffect => {
            c.circle(8.0, 8.0, 6.0, 1.3);
            c.fill(&[(8.0, 2.0), (11.0, 2.8), (13.2, 5.0), (14.0, 8.0), (13.2, 11.0), (11.0, 13.2), (8.0, 14.0)], color);
            c.line(&[(8.0, 2.0), (8.0, 14.0)], 1.1);
        }
        Icon::BlurEffect => {
            c.disc(8.0, 8.0, 6.4, shade(color, 0.25));
            c.disc(8.0, 8.0, 4.6, shade(color, 0.5));
            c.disc(8.0, 8.0, 2.6, color);
        }
        Icon::SarFolder => {
            c.fill(&[(1.5, 3.5), (6.0, 3.5), (7.5, 5.0), (14.5, 5.0), (14.5, 13.0), (1.5, 13.0)], shade(color, 0.8));
            c.rect_fill(1.5, 6.5, 14.5, 13.0, 1.0, color);
            let dark = Color32::from_rgb(36, 62, 24);
            c.rect_fill(5.5, 8.6, 9.5, 12.2, 0.5, dark);
            c.disc(7.5, 8.4, 1.25, dark);
            c.disc(9.8, 10.4, 1.25, dark);
        }
        Icon::AssetReference => {
            c.fill(&[(3.0, 1.5), (10.0, 1.5), (13.0, 4.5), (13.0, 14.5), (3.0, 14.5)], shade(color, 0.35));
            c.closed(&[(3.0, 1.5), (10.0, 1.5), (13.0, 4.5), (13.0, 14.5), (3.0, 14.5)], 1.2);
            c.circle(6.6, 10.2, 2.0, 1.2);
            c.circle(9.4, 7.4, 2.0, 1.2);
        }
        Icon::ShaderEffect => {
            c.rect(1.5, 2.5, 14.5, 13.5, 1.5, 1.2);
            c.line(&[(6.0, 5.5), (3.8, 8.0), (6.0, 10.5)], 1.3);
            c.line(&[(10.0, 5.5), (12.2, 8.0), (10.0, 10.5)], 1.3);
            c.line(&[(8.9, 5.0), (7.1, 11.0)], 1.1);
        }
        Icon::Sliders => {
            for (x, knob) in [(4.0, 10.0), (8.0, 5.0), (12.0, 9.0)] {
                c.line(&[(x, 2.0), (x, 14.0)], 1.2);
                c.rect_fill(x - 1.8, knob - 1.2, x + 1.8, knob + 1.2, 0.5, color);
            }
        }
        Icon::Game => {
            c.rect_fill(1.5, 5.0, 14.5, 12.0, 3.0, shade(color, 0.7));
            c.line(&[(4.0, 8.5), (7.0, 8.5)], 1.3);
            c.line(&[(5.5, 7.0), (5.5, 10.0)], 1.3);
            c.disc(10.5, 7.8, 0.9, color);
            c.disc(12.0, 9.5, 0.9, color);
        }
        Icon::Shared => {
            c.circle(4.0, 8.0, 2.2, 1.3);
            c.circle(12.0, 4.0, 2.2, 1.3);
            c.circle(12.0, 12.0, 2.2, 1.3);
            c.line(&[(6.0, 7.0), (10.0, 5.0)], 1.2);
            c.line(&[(6.0, 9.0), (10.0, 11.0)], 1.2);
        }
        Icon::Mesh => {
            let outer = [(8.0, 1.5), (14.0, 5.0), (14.0, 11.0), (8.0, 14.5), (2.0, 11.0), (2.0, 5.0)];
            c.fill(&outer, shade(color, 0.45));
            c.closed(&outer, 1.2);
            for corner in [(8.0, 1.5), (14.0, 11.0), (2.0, 11.0)] {
                c.line(&[(8.0, 8.0), corner], 1.0);
            }
            c.line(&[(2.0, 5.0), (14.0, 5.0)], 0.9);
            c.disc(8.0, 8.0, 1.0, color);
        }
        Icon::Model => {
            for (x0, y0, x1, y1) in [(1.5, 1.5, 4.5, 1.5), (1.5, 1.5, 1.5, 4.5), (14.5, 1.5, 11.5, 1.5), (14.5, 1.5, 14.5, 4.5), (1.5, 14.5, 4.5, 14.5), (1.5, 14.5, 1.5, 11.5), (14.5, 14.5, 11.5, 14.5), (14.5, 14.5, 14.5, 11.5)] {
                c.line(&[(x0, y0), (x1, y1)], 1.2);
            }
            c.rect_fill(4.0, 7.5, 8.5, 12.0, 0.8, color);
            c.rect_fill(9.0, 8.5, 12.0, 12.0, 0.8, shade(color, 0.75));
            c.disc(9.5, 5.5, 2.2, shade(color, 1.2));
        }
        Icon::ModelFile => {
            let page = [(2.5, 1.5), (9.5, 1.5), (13.5, 5.5), (13.5, 14.5), (2.5, 14.5)];
            c.fill(&page, shade(color, 0.3));
            c.closed(&page, 1.2);
            c.line(&[(9.5, 1.5), (9.5, 5.5), (13.5, 5.5)], 1.0);
            let (top, left, right, bottom) = ((8.0, 6.0), (5.0, 7.7), (11.0, 7.7), (8.0, 9.4));
            c.fill(&[top, right, bottom, left], color);
            c.fill(&[left, bottom, (8.0, 13.0), (5.0, 11.3)], shade(color, 0.75));
            c.fill(&[bottom, right, (11.0, 11.3), (8.0, 13.0)], shade(color, 0.55));
        }
        Icon::Highlight => {
            c.rect(1.5, 1.5, 14.5, 14.5, 2.5, 1.6);
            c.rect_fill(4.5, 4.5, 11.5, 11.5, 1.0, shade(color, 0.55));
            c.rect(4.5, 4.5, 11.5, 11.5, 1.0, 1.0);
        }
        Icon::Animation => {
            c.line(&[(1.5, 11.0), (14.5, 11.0)], 1.2);
            for (x, y) in [(3.5, 11.0), (8.0, 11.0), (12.5, 11.0)] {
                c.fill(&[(x, y - 2.2), (x + 2.2, y), (x, y + 2.2), (x - 2.2, y)], color);
            }
            c.line(&[(3.5, 6.0), (6.0, 3.0), (9.5, 6.5), (12.5, 2.5)], 1.3);
        }
        Icon::Rig => {
            c.disc(8.0, 3.0, 1.8, color);
            c.line(&[(8.0, 5.0), (8.0, 10.0)], 1.5);
            c.line(&[(3.5, 8.5), (8.0, 6.0), (12.5, 8.5)], 1.4);
            c.line(&[(5.0, 14.5), (8.0, 10.0), (11.0, 14.5)], 1.4);
            for (x, y) in [(8.0, 6.0), (8.0, 10.0)] {
                c.disc(x, y, 1.0, shade(color, 1.3));
            }
        }
        Icon::Animator => {
            c.circle(8.0, 8.0, 6.3, 1.3);
            c.fill(&[(6.3, 4.8), (11.5, 8.0), (6.3, 11.2)], color);
        }
        Icon::Bone => {
            c.line(&[(4.5, 11.5), (11.5, 4.5)], 2.2);
            for (x, y) in [(2.8, 11.2), (4.8, 13.2), (11.2, 2.8), (13.2, 4.8)] {
                c.disc(x, y, 1.9, color);
            }
        }
        Icon::Memory => {
            c.rect_fill(3.5, 3.5, 12.5, 12.5, 1.2, shade(color, 0.45));
            c.rect(3.5, 3.5, 12.5, 12.5, 1.2, 1.2);
            for offset in [5.5, 8.0, 10.5] {
                c.line(&[(offset, 1.0), (offset, 3.5)], 1.1);
                c.line(&[(offset, 12.5), (offset, 15.0)], 1.1);
                c.line(&[(1.0, offset), (3.5, offset)], 1.1);
                c.line(&[(12.5, offset), (15.0, offset)], 1.1);
            }
            c.rect_fill(6.0, 6.0, 10.0, 10.0, 0.6, color);
        }
        Icon::Input => {
            c.rect(4.0, 1.5, 12.0, 14.5, 4.0, 1.3);
            c.line(&[(8.0, 1.5), (8.0, 6.5)], 1.2);
            c.line(&[(4.2, 6.5), (11.8, 6.5)], 1.2);
            c.rect_fill(6.9, 3.0, 9.1, 5.2, 1.0, color);
        }
        Icon::Tween => {
            c.line(&[(1.5, 14.5), (14.5, 14.5)], 1.0);
            c.line(&[(1.5, 14.5), (1.5, 1.5)], 1.0);
            let points: Vec<(f32, f32)> = (0..=16)
                .map(|step| {
                    let t = step as f32 / 16.0;
                    let eased = t * t * (3.0 - 2.0 * t);
                    (2.5 + t * 11.0, 13.0 - eased * 10.5)
                })
                .collect();
            c.line(&points, 1.4);
            c.disc(13.5, 2.5, 1.4, color);
        }
        Icon::Wire => {
            let points: Vec<(f32, f32)> = (0..=20)
                .map(|step| {
                    let t = step as f32 / 20.0;
                    (3.0 + t * 10.0, 8.0 + (t * std::f32::consts::TAU).sin() * 3.5)
                })
                .collect();
            c.line(&points, 1.5);
            c.disc(2.5, 8.0, 2.0, color);
            c.disc(13.5, 8.0, 2.0, color);
        }
        Icon::Trail => {
            let steps = 8;
            let curve = |t: f32| (1.5 + t * 9.5, 14.0 - t * 8.5 - (t * std::f32::consts::PI).sin() * 2.2);
            for step in 0..steps {
                let (from, to) = (step as f32 / steps as f32, (step + 1) as f32 / steps as f32);
                let ((x0, y0), (x1, y1)) = (curve(from), curve(to));
                let length = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt().max(1e-3);
                let (nx, ny) = (-(y1 - y0) / length, (x1 - x0) / length);
                let (w0, w1) = (0.4 + from * 2.0, 0.4 + to * 2.0);
                let alpha = (0.2 + 0.8 * to) * color.a() as f32 / 255.0;
                let tint = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), (alpha * 255.0) as u8);
                c.fill(&[(x0 + nx * w0, y0 + ny * w0), (x1 + nx * w1, y1 + ny * w1), (x1 - nx * w1, y1 - ny * w1), (x0 - nx * w0, y0 - ny * w0)], tint);
            }
            c.rect_fill(10.0, 1.0, 15.0, 6.0, 0.9, color);
        }
        Icon::Behaviour => {
            let page = [(2.5, 1.5), (9.5, 1.5), (12.5, 4.5), (12.5, 8.0), (8.0, 14.5), (2.5, 14.5)];
            c.fill(&[(2.5, 1.5), (9.5, 1.5), (12.5, 4.5), (12.5, 14.5), (2.5, 14.5)], shade(color, 0.3));
            c.line(&page, 1.2);
            c.line(&[(2.5, 14.5), (2.5, 1.5)], 1.2);
            for y in [5.0, 7.5] {
                c.line(&[(5.0, y), (10.0, y)], 1.2);
            }
            c.disc(11.5, 11.5, 3.9, shade(color, 0.25));
            c.circle(11.5, 11.5, 3.2, 1.2);
            c.disc(11.5, 11.5, 1.3, color);
        }
        Icon::ServerThread | Icon::Spawnable => {
            let page = [(2.5, 1.5), (9.0, 1.5), (12.0, 4.5), (12.0, 7.5), (7.5, 7.5), (7.5, 14.5), (2.5, 14.5)];
            c.fill(&[(2.5, 1.5), (9.0, 1.5), (12.0, 4.5), (12.0, 14.5), (2.5, 14.5)], shade(color, 0.3));
            c.closed(&page, 1.2);
            for y in [5.0, 7.5] {
                c.line(&[(4.5, y), (6.5, y)], 1.2);
            }
            c.disc(11.8, 11.8, 4.0, shade(color, 0.25));
            if icon == Icon::ServerThread {
                c.line(&[(10.2, 8.8), (10.2, 13.2)], 1.3);
                c.line(&[(13.4, 8.8), (13.4, 13.2)], 1.3);
                c.arrow_head((10.2, 15.0), (0.0, 1.0), 2.2);
                c.arrow_head((13.4, 15.0), (0.0, 1.0), 2.2);
            } else {
                c.circle(11.8, 11.8, 3.3, 1.2);
                c.line(&[(11.8, 10.0), (11.8, 13.6)], 1.3);
                c.line(&[(10.0, 11.8), (13.6, 11.8)], 1.3);
            }
        }
        Icon::Popup => {
            c.rect(1.5, 1.5, 10.5, 9.0, 1.0, 1.2);
            c.rect_fill(5.0, 6.0, 14.5, 14.0, 1.0, shade(color, 0.35));
            c.rect(5.0, 6.0, 14.5, 14.0, 1.0, 1.2);
            c.rect_fill(5.0, 6.0, 14.5, 8.5, 1.0, color);
        }
        Icon::Message => {
            c.rect(1.5, 2.0, 14.5, 11.0, 2.0, 1.3);
            c.fill(&[(4.0, 10.5), (8.0, 10.5), (4.0, 14.5)], color);
            for x in [5.0, 8.0, 11.0] {
                c.disc(x, 6.5, 1.0, color);
            }
        }
        Icon::Database => {
            let ellipse = |y: f32, from: f32, to: f32| -> Vec<(f32, f32)> {
                (0..=20)
                    .map(|step| {
                        let angle = (from + (to - from) * step as f32 / 20.0).to_radians();
                        (8.0 + 5.5 * angle.cos(), y + 2.0 * angle.sin())
                    })
                    .collect()
            };
            c.closed(&ellipse(3.5, 0.0, 360.0), 1.2);
            c.line(&ellipse(8.0, 0.0, 180.0), 1.2);
            c.line(&ellipse(12.5, 0.0, 180.0), 1.2);
            c.line(&[(2.5, 3.5), (2.5, 12.5)], 1.2);
            c.line(&[(13.5, 3.5), (13.5, 12.5)], 1.2);
        }
        Icon::Scenes => {
            c.rect_fill(2.0, 6.5, 14.0, 14.0, 1.0, shade(color, 0.35));
            c.rect(2.0, 6.5, 14.0, 14.0, 1.0, 1.2);
            c.closed(&[(1.8, 5.2), (13.5, 2.0), (14.2, 4.3), (2.5, 7.4)], 1.2);
            c.line(&[(5.5, 4.3), (6.8, 6.6)], 1.1);
            c.line(&[(9.2, 3.3), (10.5, 5.6)], 1.1);
        }
        Icon::Plug => {
            c.line(&[(6.0, 1.5), (6.0, 5.0)], 1.4);
            c.line(&[(10.0, 1.5), (10.0, 5.0)], 1.4);
            c.rect_fill(3.5, 5.0, 12.5, 10.0, 1.5, color);
            c.fill(&[(5.5, 10.0), (10.5, 10.0), (9.0, 12.0), (7.0, 12.0)], color);
            c.line(&[(8.0, 12.0), (8.0, 15.0)], 1.4);
        }
        Icon::Tag => {
            let outline = [(2.0, 2.0), (8.5, 2.0), (14.5, 8.0), (8.0, 14.5), (2.0, 8.5)];
            c.fill(&[(2.0, 2.0), (8.5, 2.0), (14.5, 8.0), (8.0, 14.5), (2.0, 8.5)], shade(color, 0.35));
            c.closed(&outline, 1.3);
            c.disc(5.5, 5.5, 1.4, color);
        }
        Icon::PhysicsObject => {
            c.arc(8.0, 5.5, 3.0, 180.0, 360.0, 1.5);
            c.fill(&[(3.5, 6.0), (12.5, 6.0), (14.5, 14.5), (1.5, 14.5)], color);
            c.line(&[(6.0, 10.5), (10.0, 10.5)], 1.2);
        }
        Icon::Selection => {
            for (x0, y0, x1, y1) in [(1.5, 1.5, 4.0, 1.5), (6.0, 1.5, 8.5, 1.5), (10.5, 1.5, 12.5, 1.5), (1.5, 1.5, 1.5, 4.0), (1.5, 6.0, 1.5, 8.5), (1.5, 10.5, 1.5, 12.5), (12.5, 1.5, 12.5, 4.0), (1.5, 12.5, 4.0, 12.5)] {
                c.line(&[(x0, y0), (x1, y1)], 1.2);
            }
            c.fill(&[(7.0, 6.5), (15.0, 10.0), (11.5, 11.0), (14.0, 14.5), (12.5, 15.3), (10.2, 12.0), (8.0, 14.5)], color);
        }
        Icon::Plugin => {
            c.rect_fill(2.0, 5.5, 11.0, 14.5, 1.2, color);
            c.disc(6.5, 4.5, 2.2, color);
            c.disc(12.0, 10.0, 2.2, color);
            c.disc(6.5, 10.0, 1.3, shade(color, 0.35));
        }
        Icon::Widget => {
            c.rect(1.5, 2.0, 14.5, 14.0, 1.2, 1.3);
            c.rect_fill(1.5, 2.0, 14.5, 4.8, 1.2, color);
            c.rect_fill(4.0, 7.0, 7.5, 11.5, 0.6, shade(color, 0.6));
            c.disc(10.5, 9.25, 1.8, color);
        }
        Icon::Shadable => {
            c.rect(1.5, 5.0, 10.5, 14.0, 1.0, 1.2);
            c.rect_fill(5.0, 2.0, 14.5, 11.0, 1.5, shade(color, 0.45));
            c.rect(5.0, 2.0, 14.5, 11.0, 1.5, 1.2);
            c.line(&[(9.75, 4.0), (9.75, 9.0)], 1.1);
            c.line(&[(7.25, 6.5), (12.25, 6.5)], 1.1);
        }
        Icon::Voxels | Icon::VoxelChunk => {
            let top = [(8.0, 1.5), (14.0, 5.0), (8.0, 8.5), (2.0, 5.0)];
            c.fill(&top, color);
            c.fill(&[(2.0, 5.0), (8.0, 8.5), (8.0, 14.5), (2.0, 11.0)], shade(color, 0.6));
            c.fill(&[(8.0, 8.5), (14.0, 5.0), (14.0, 11.0), (8.0, 14.5)], shade(color, 0.4));
            if icon == Icon::Voxels {
                let dark = shade(color, 0.2);
                let grid = Canvas { painter: c.painter, rect: c.rect, color: dark };
                grid.line(&[(5.0, 3.25), (11.0, 6.75)], 0.8);
                grid.line(&[(11.0, 3.25), (5.0, 6.75)], 0.8);
                grid.line(&[(5.0, 6.75), (5.0, 12.75)], 0.8);
                grid.line(&[(2.0, 8.0), (8.0, 11.5)], 0.8);
                grid.line(&[(11.0, 6.75), (11.0, 12.75)], 0.8);
                grid.line(&[(8.0, 11.5), (14.0, 8.0)], 0.8);
            }
        }
        Icon::Terrain => {
            c.fill(&[(1.0, 14.0), (6.0, 4.0), (9.0, 9.5), (11.0, 7.0), (15.0, 14.0)], color);
            c.fill(&[(4.5, 7.0), (6.0, 4.0), (7.5, 7.0), (6.0, 6.2)], Color32::from_rgb(236, 240, 246));
            c.fill(&[(1.0, 14.0), (15.0, 14.0), (15.0, 15.0), (1.0, 15.0)], Color32::from_rgb(90, 160, 220));
        }
        Icon::VoxelGraph => {
            c.line(&[(6.0, 4.0), (8.0, 4.0), (10.0, 8.0)], 1.1);
            c.line(&[(6.0, 12.0), (8.0, 12.0), (10.0, 8.0)], 1.1);
            c.rect_fill(1.5, 2.0, 6.0, 6.0, 1.0, color);
            c.rect_fill(1.5, 10.0, 6.0, 14.0, 1.0, color);
            c.rect_fill(10.0, 6.0, 14.5, 10.0, 1.0, shade(color, 0.8));
        }
        Icon::Wave => {
            for (offset, width) in [(5.5, 1.4), (10.5, 1.4)] {
                let points: Vec<(f32, f32)> = (0..=24)
                    .map(|step| {
                        let t = step as f32 / 24.0;
                        (1.5 + t * 13.0, offset + (t * std::f32::consts::TAU * 1.5).sin() * 1.8)
                    })
                    .collect();
                c.line(&points, width);
            }
        }
        Icon::Blades => {
            c.line(&[(2.0, 14.5), (14.0, 14.5)], 1.2);
            let blade = |base: f32, lean: f32, height: f32| -> Vec<(f32, f32)> {
                (0..=10)
                    .map(|step| {
                        let t = step as f32 / 10.0;
                        (base + lean * t * t, 14.5 - height * t)
                    })
                    .collect()
            };
            c.line(&blade(4.5, -2.0, 9.0), 1.3);
            c.line(&blade(8.0, 1.5, 12.5), 1.3);
            c.line(&blade(11.5, 2.5, 8.0), 1.3);
        }
        Icon::EditableMesh | Icon::EditableImage => {
            if icon == Icon::EditableMesh {
                let outer = [(7.0, 1.5), (12.5, 4.5), (12.5, 10.0), (7.0, 13.0), (1.5, 10.0), (1.5, 4.5)];
                c.fill(&outer, shade(color, 0.45));
                c.closed(&outer, 1.1);
                c.line(&[(7.0, 7.25), (7.0, 1.5)], 0.9);
                c.line(&[(7.0, 7.25), (12.5, 10.0)], 0.9);
                c.line(&[(7.0, 7.25), (1.5, 10.0)], 0.9);
            } else {
                c.rect(1.5, 1.5, 12.5, 11.5, 1.0, 1.2);
                c.fill(&[(3.0, 10.0), (6.0, 6.0), (8.5, 8.5), (10.0, 7.0), (11.5, 10.0)], color);
            }
            let pencil = Color32::from_rgb(250, 208, 80);
            let marker = Canvas { painter: c.painter, rect: c.rect, color: pencil };
            marker.line(&[(9.5, 14.0), (14.5, 9.0)], 2.2);
            marker.fill(&[(8.4, 15.1), (9.0, 12.6), (10.9, 14.5)], pencil);
        }
        Icon::Generic => {
            c.rect(2.5, 2.5, 13.5, 13.5, 2.0, 1.4);
            c.disc(8.0, 8.0, 2.0, color);
        }
        Icon::Extension => {
            c.rect(2.5, 5.5, 11.0, 14.0, 1.5, 1.4);
            c.disc(6.75, 4.0, 2.1, color);
            c.disc(12.6, 9.75, 2.1, color);
            c.disc(6.75, 9.75, 1.3, color);
        }
        Icon::GuiFrame => {
            c.rect(2.0, 3.5, 14.0, 12.5, 1.0, 1.4);
            c.rect_fill(4.0, 5.5, 9.0, 10.5, 0.8, shade(color, 0.6));
        }
        Icon::GuiText => {
            c.line(&[(3.5, 3.5), (12.5, 3.5)], 1.6);
            c.line(&[(8.0, 3.5), (8.0, 13.0)], 1.6);
            c.line(&[(6.0, 13.0), (10.0, 13.0)], 1.2);
        }
        Icon::GuiScroll => {
            c.rect(2.0, 2.5, 14.0, 13.5, 1.0, 1.3);
            c.rect_fill(11.0, 4.0, 12.8, 8.5, 0.8, color);
            c.line(&[(4.0, 5.5), (9.0, 5.5)], 1.1);
            c.line(&[(4.0, 8.0), (9.0, 8.0)], 1.1);
            c.line(&[(4.0, 10.5), (9.0, 10.5)], 1.1);
        }
        Icon::GuiBillboard => {
            c.rect(2.0, 2.0, 14.0, 9.0, 1.0, 1.3);
            c.line(&[(8.0, 9.0), (8.0, 14.5)], 1.4);
            c.line(&[(5.5, 14.5), (10.5, 14.5)], 1.2);
        }
        Icon::GuiSurface => {
            c.closed(&[(2.0, 5.0), (8.0, 2.0), (14.0, 5.0), (14.0, 11.5), (8.0, 14.5), (2.0, 11.5)], 1.2);
            c.fill(&[(8.0, 8.0), (14.0, 5.0), (14.0, 11.5), (8.0, 14.5)], shade(color, 0.7));
        }
        Icon::GuiCanvas => {
            c.rect(4.5, 2.0, 14.0, 10.0, 1.0, 1.2);
            c.rect_fill(2.0, 6.0, 11.5, 14.0, 1.0, shade(color, 0.7));
        }
        Icon::GuiViewport => {
            c.rect(1.5, 2.5, 14.5, 13.5, 1.0, 1.3);
            c.closed(&[(5.0, 6.5), (8.0, 5.0), (11.0, 6.5), (11.0, 10.0), (8.0, 11.5), (5.0, 10.0)], 1.1);
        }
        Icon::GuiVideo => {
            c.rect(1.5, 2.5, 14.5, 13.5, 1.0, 1.3);
            for x in [4.0, 6.5, 9.0, 11.5] {
                c.disc(x, 4.6, 0.55, color);
                c.disc(x, 11.4, 0.55, color);
            }
            c.fill(&[(6.3, 6.3), (10.4, 8.0), (6.3, 9.7)], color);
        }
        Icon::GuiList => {
            for y in [4.0, 8.0, 12.0] {
                c.disc(3.5, y, 1.1, color);
                c.line(&[(6.0, y), (13.5, y)], 1.4);
            }
        }
        Icon::GuiGrid => {
            for (x, y) in [(2.5, 2.5), (9.0, 2.5), (2.5, 9.0), (9.0, 9.0)] {
                c.rect_fill(x, y, x + 4.5, y + 4.5, 0.8, color);
            }
        }
        Icon::GuiStroke => {
            c.rect(2.5, 2.5, 13.5, 13.5, 2.5, 2.2);
        }
        Icon::GuiCorner => {
            c.arc(13.0, 13.0, 10.0, 180.0, 270.0, 1.8);
        }
        Icon::GuiGradient => {
            for (index, x) in [3.0, 6.0, 9.0, 12.0].into_iter().enumerate() {
                c.rect_fill(x - 1.5, 3.0, x + 1.5, 13.0, 0.0, shade(color, 1.0 - index as f32 * 0.22));
            }
        }
        Icon::GuiPadding => {
            c.rect(1.5, 1.5, 14.5, 14.5, 1.0, 1.0);
            c.rect_fill(4.5, 4.5, 11.5, 11.5, 0.8, shade(color, 0.7));
        }
        Icon::GuiConstraint => {
            c.rect(3.0, 3.0, 13.0, 13.0, 0.5, 1.1);
            c.arrow_head((14.5, 14.5), (1.0, 1.0), 3.0);
            c.arrow_head((1.5, 1.5), (-1.0, -1.0), 3.0);
        }
        Icon::OverlapBox => {
            c.rect(1.5, 4.5, 11.5, 14.5, 1.0, 1.2);
            c.rect_fill(4.5, 1.5, 14.5, 11.5, 1.0, shade(color, 0.35));
            c.rect(4.5, 1.5, 14.5, 11.5, 1.0, 1.2);
            c.disc(8.0, 8.0, 2.6, color);
        }
        Icon::Layer => {
            c.fill(&[(8.0, 2.0), (15.0, 5.5), (8.0, 9.0), (1.0, 5.5)], shade(color, 0.45));
            c.closed(&[(8.0, 2.0), (15.0, 5.5), (8.0, 9.0), (1.0, 5.5)], 1.1);
            c.line(&[(1.0, 9.0), (8.0, 12.5), (15.0, 9.0)], 1.1);
            c.circle(8.0, 5.5, 1.6, 1.0);
        }
        Icon::GuiSink | Icon::Detector => {
            c.fill(&[(4.0, 2.0), (12.0, 9.5), (8.5, 10.0), (10.5, 14.0), (8.8, 14.8), (6.8, 10.8), (4.0, 13.0)], color);
            if icon == Icon::Detector {
                c.circle(4.0, 2.0, 2.0, 1.0);
            }
        }
    }
}

pub fn for_class(class_name: &str) -> Icon {
    known(class_name).unwrap_or_else(|| inherited(class_name))
}

fn inherited(class_name: &str) -> Icon {
    if shade_core::custom::find(class_name).is_some() {
        return Icon::Package;
    }
    if let Some(icon) = shade_core::instance::class_registry().get(class_name).and_then(|class| class.ancestry().skip(1).find_map(|ancestor| known(ancestor.name))) {
        return icon;
    }
    if shade_core::extension::is_extension_class(class_name) { Icon::Extension } else { Icon::Generic }
}

#[derive(Default)]
struct ClassTextures {
    pending: Option<Vec<(String, Option<egui::ColorImage>)>>,
    textures: std::collections::HashMap<String, egui::TextureHandle>,
}

static CLASS_TEXTURES: std::sync::LazyLock<std::sync::Mutex<ClassTextures>> = std::sync::LazyLock::new(Default::default);

pub fn set_class_icons(images: Vec<(String, Option<egui::ColorImage>)>) {
    if let Ok(mut textures) = CLASS_TEXTURES.lock() {
        textures.pending = Some(images);
    }
}

fn class_texture(ctx: &egui::Context, class_name: &str) -> Option<egui::TextureId> {
    let mut textures = CLASS_TEXTURES.lock().ok()?;
    if let Some(pending) = textures.pending.take() {
        textures.textures.clear();
        for (name, image) in pending {
            if let Some(image) = image {
                let handle = ctx.load_texture(format!("class-icon-{name}"), image, egui::TextureOptions::LINEAR);
                textures.textures.insert(name, handle);
            }
        }
    }
    if textures.textures.is_empty() {
        return None;
    }
    let class = shade_core::instance::class_registry().get(class_name);
    let names: Vec<&str> = match class {
        Some(class) => class.ancestry().map(|ancestor| ancestor.name).collect(),
        None => vec![class_name],
    };
    names.into_iter().find_map(|name| textures.textures.get(name).map(egui::TextureHandle::id))
}

pub fn paint_class(painter: &egui::Painter, rect: Rect, class_name: &str, color: Color32) {
    match class_texture(painter.ctx(), class_name) {
        Some(texture) => {
            painter.image(texture, rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        None => paint(painter, rect, for_class(class_name), color),
    }
}

pub fn class_icon(ui: &mut egui::Ui, class_name: &str, size: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let color = color_for(ui, for_class(class_name));
    paint_class(ui.painter(), rect, class_name, color);
    response
}

pub fn instance_icon(ui: &mut egui::Ui, instance: &Instance, size: f32) -> egui::Response {
    if instance.class().meta.custom.is_some() || class_texture(ui.ctx(), instance.class_name()).is_some() {
        return class_icon(ui, instance.class_name(), size);
    }
    icon(ui, for_instance(instance), size)
}

fn known(class_name: &str) -> Option<Icon> {
    Some(match class_name {
        "Part" | "BasePart" => Icon::Block,
        "Union" => Icon::Union,
        "Material" => Icon::Material,
        "Weld" => Icon::Weld,
        "Folder" => Icon::Folder,
        "SyncFolder" => Icon::SyncFolder,
        "FileDirectory" => Icon::FolderOpen,
        "FileAsset" => Icon::File,
        "Camera" => Icon::Camera,
        "Script" => Icon::Script,
        "ModuleScript" => Icon::Module,
        "Workspace" => Icon::Globe,
        "FileStorage" => Icon::Drive,
        "RenderedStorage" => Icon::Storage,
        "GameStorage" => Icon::Crate,
        "GameUI" => Icon::GameUi,
        "GameScriptService" => Icon::Gear,
        "GameModuleService" => Icon::ModuleLibrary,
        "LightingService" => Icon::Bulb,
        "SoundService" => Icon::Speaker,
        "LoadingService" => Icon::Hourglass,
        "ServerScriptService" => Icon::ServerScripts,
        "NetworkingService" | "ConnectionService" => Icon::Antenna,
        "EnvironmentService" => Icon::Key,
        "AssetService" => Icon::Image,
        "RunService" => Icon::Timer,
        "Skybox" => Icon::Sky,
        "TimeOfDay" => Icon::Clock,
        "Clouds" | "VolumetricClouds" => Icon::Cloud,
        "SkyImage" => Icon::Sky,
        "Atmosphere" | "EffectMedium" | "EffectMedium2D" | "FogVolume" => Icon::Fog,
        "LightTexture" => Icon::Image,
        "LensFlare" => Icon::Highlight,
        "ReflectionProbe" => Icon::Ball,
        "PostProcessing" => Icon::Film,
        "PostProcessingVolume" => Icon::PostVolume,
        "OutlineEffect" => Icon::OutlineEffect,
        "CelShadingEffect" => Icon::CelEffect,
        "PosterizeEffect" => Icon::PosterizeEffect,
        "PixelateEffect" => Icon::PixelateEffect,
        "ColorGradeEffect" => Icon::GradeEffect,
        "BlurEffect" => Icon::BlurEffect,
        "ShaderEffect" | "PostEffect" => Icon::ShaderEffect,
        "SarFolder" | "SarService" => Icon::SarFolder,
        "AssetReference" => Icon::AssetReference,
        "LightManager" => Icon::Sliders,
        "PointLight" | "Light" => Icon::PointLight,
        "SpotLight" => Icon::SpotLight,
        "SurfaceLight" => Icon::SurfaceLight,
        "PartLight" => Icon::PartLight,
        "DataModel" => Icon::Game,
        "MeshPart" => Icon::Mesh,
        "Model" => Icon::Model,
        "Highlight" => Icon::Highlight,
        "OverlapBox" => Icon::OverlapBox,
        "LayerInstance" => Icon::Layer,
        "Animation" => Icon::Animation,
        "AnimationController" => Icon::Rig,
        "Animator" => Icon::Animator,
        "Bone" => Icon::Bone,
        "Trail" => Icon::Trail,
        "MemoryService" => Icon::Memory,
        "UserInputService" => Icon::Input,
        "TweenService" => Icon::Tween,
        "BaseScript" => Icon::Script,
        "Sound" | "SoundOutput" | "WiredSound" => Icon::Speaker,
        "SoundEmitter" => Icon::Antenna,
        "Wire" => Icon::Wire,
        "Texture" => Icon::Image,
        "ScreenGui" | "LayerCollector" | "GuiBase2d" => Icon::Window,
        "Frame" | "GuiObject" => Icon::GuiFrame,
        "TextLabel" => Icon::GuiText,
        "ImageLabel" => Icon::Image,
        "ScrollingFrame" => Icon::GuiScroll,
        "BillboardGui" => Icon::GuiBillboard,
        "SurfaceGui" => Icon::GuiSurface,
        "CanvasGroup" => Icon::GuiCanvas,
        "ViewportFrame" => Icon::GuiViewport,
        "VideoFrame" => Icon::GuiVideo,
        "UIListLayout" | "UILayout" => Icon::GuiList,
        "UIGridLayout" => Icon::GuiGrid,
        "UIStroke" => Icon::GuiStroke,
        "UICorner" => Icon::GuiCorner,
        "UIGradient" => Icon::GuiGradient,
        "UIPadding" | "UIScale" => Icon::GuiPadding,
        "UISizeConstraint" | "UIAspectRatioConstraint" | "UITextSizeConstraint" | "UIComponent" => Icon::GuiConstraint,
        "UISink" => Icon::GuiSink,
        "BehaviourScript" => Icon::Behaviour,
        "ServerScript" => Icon::ServerThread,
        "SpawnableScript" => Icon::Spawnable,
        "PopupService" => Icon::Popup,
        "MessagingService" => Icon::Message,
        "DataStoreService" => Icon::Database,
        "SceneService" => Icon::Scenes,
        "BuildService" => Icon::Plug,
        "CollectionService" => Icon::Tag,
        "DebrisService" => Icon::Trash,
        "PhysicsService" => Icon::Collision,
        "PhysicsObject" => Icon::PhysicsObject,
        "SelectionService" => Icon::Selection,
        "PluginGUI" => Icon::Plugin,
        "PluginWidget" => Icon::Widget,
        "Shadable" => Icon::Shadable,
        "VoxelService" => Icon::Voxels,
        "VoxelChunk" => Icon::VoxelChunk,
        "VoxelGraph" => Icon::VoxelGraph,
        "TerrainGenerator" => Icon::Terrain,
        "WaveModifier" | "VoxelModifier" => Icon::Wave,
        "BladeModifier" => Icon::Blades,
        "EditableMesh" => Icon::EditableMesh,
        "EditableImage" => Icon::EditableImage,
        "InputSinkDetector" => Icon::Detector,
        "SoundBehaviour" => Icon::SoundBlock,
        "SoundModifier" | "SoundEqualizer" | "SoundLowPass" | "SoundHighPass" | "SoundEcho" | "SoundReverb" | "SoundDistortion" | "SoundGain"
        | "SoundPitch" | "SoundTremolo" | "SoundChorus" | "SoundPan" | "SoundCompressor" => Icon::Sliders,
        _ => return None,
    })
}

pub fn for_instance(instance: &Instance) -> Icon {
    if let Some(part) = Part::cast(instance) {
        return match part.shape() {
            PartShape::Block => Icon::Block,
            PartShape::Ball => Icon::Ball,
            PartShape::Cylinder => Icon::Cylinder,
            PartShape::Wedge => Icon::Wedge,
        };
    }
    if instance.is_data_model() && instance.name() == shade_core::instance::game::SHARED_NAME {
        return Icon::Shared;
    }
    if is_model_file_folder(instance) {
        return Icon::ModelFile;
    }
    for_class(instance.class_name())
}

fn is_model_file_folder(instance: &Instance) -> bool {
    instance.class_name() == "Folder"
        && !instance.archivable()
        && instance.find_first_child(shade_core::mesh::import::LOAD_MODEL, false).is_some_and(|model| model.class_name() == "Model")
}

pub fn color_for(ui: &egui::Ui, icon: Icon) -> Color32 {
    tint(icon).unwrap_or_else(|| ui.visuals().text_color())
}

pub fn icon(ui: &mut egui::Ui, icon: Icon, size: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let color = color_for(ui, icon);
    paint(ui.painter(), rect, icon, color);
    response
}

pub fn icon_button(ui: &mut egui::Ui, icon: Icon, size: f32, hint: &str, enabled: bool) -> egui::Response {
    let padding = 6.0;
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size + padding * 2.0, size + padding * 2.0), sense);
    let visuals = if enabled { ui.style().interact(&response).clone() } else { ui.visuals().widgets.noninteractive.clone() };
    ui.painter().rect_filled(rect, 5.0, visuals.weak_bg_fill);
    let color = if enabled { visuals.text_color() } else { ui.visuals().weak_text_color() };
    paint(ui.painter(), rect.shrink(padding), icon, color);
    response.on_hover_text(hint)
}
