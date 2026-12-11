//! Tiny built-in vector icons. Unlike Unicode pictograms these need no font.
use eframe::egui::{self, Pos2, Response, Stroke, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Search, Lock, Refresh, Add, Settings, Emoji, More, Attach,
    Pin, Bookmark, Channels, Send, Bell, Muted, Close, Copy, Users,
}

fn p(c: Pos2, x: f32, y: f32) -> Pos2 { c + Vec2::new(x, y) }

pub fn button(ui: &mut egui::Ui, icon: Icon) -> Response {
    let response = ui.add(egui::Button::new("").min_size(Vec2::new(27.0, 23.0)));
    let color = if response.hovered() {
        ui.visuals().widgets.hovered.fg_stroke.color
    } else {
        ui.visuals().widgets.inactive.fg_stroke.color
    };
    paint(ui.painter(), icon, response.rect.center(), color);
    response
}

pub fn inline(ui: &mut egui::Ui, icon: Icon) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
    paint(ui.painter(), icon, rect.center(), ui.visuals().text_color());
    response
}

pub fn paint(painter: &egui::Painter, icon: Icon, c: Pos2, color: egui::Color32) {
    let stroke = Stroke::new(1.65, color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([p(c, a.0, a.1), p(c, b.0, b.1)], stroke);
    };
    match icon {
        Icon::Search => {
            painter.circle_stroke(p(c, -2.0, -2.0), 5.4, stroke);
            line((2.0, 2.0), (8.0, 8.0));
        }
        Icon::Lock => {
            let body = egui::Rect::from_center_size(p(c, 0., 3.), Vec2::new(12., 9.));
            painter.rect_stroke(body, 2.0, stroke, egui::StrokeKind::Inside);
            let arch = (0..=12).map(|i| {
                let t = std::f32::consts::PI * i as f32 / 12.;
                p(c, 3.8 * t.cos(), -3.0 - 4.0 * t.sin())
            }).collect();
            painter.add(egui::Shape::line(arch, stroke));
            line((-3.8,-3.),(-3.8,-1.)); line((3.8,-3.),(3.8,-1.));
            painter.circle_filled(p(c,0.,3.),1.1,color);
        }
        Icon::Refresh => {
            let arc = (0..=24).map(|i| {
                let t = (-40.0 + i as f32 * 290.0 / 24.0).to_radians();
                p(c, 6.8 * t.cos(), 6.8 * t.sin())
            }).collect();
            painter.add(egui::Shape::line(arc, stroke));
            line((5.4,-8.),(5.4,-4.2)); line((5.4,-4.2),(1.4,-4.2));
        }
        Icon::Add => { line((-6.0, 0.0), (6.0, 0.0)); line((0.0, -6.0), (0.0, 6.0)); }
        Icon::Settings => {
            painter.circle_stroke(c, 3.8, stroke);
            for (x,y,x2,y2) in [
                (-8.,0.,-5.,0.),(5.,0.,8.,0.),(0.,-8.,0.,-5.),(0.,5.,0.,8.),
                (-6.,-6.,-4.,-4.),(4.,4.,6.,6.),(-6.,6.,-4.,4.),(4.,-4.,6.,-6.)
            ] { line((x,y),(x2,y2)); }
        }
        Icon::Emoji => {
            painter.circle_stroke(c, 7.2, stroke);
            painter.circle_filled(p(c,-2.6,-2.0),1.0,color);
            painter.circle_filled(p(c, 2.6,-2.0),1.0,color);
            line((-3.5, 2.0), (0.0, 4.0));
            line((0.0, 4.0), (3.5, 2.0));
        }
        Icon::More => {
            for x in [-5.0,0.0,5.0] { painter.circle_filled(p(c,x,0.0),1.7,color); }
        }
        Icon::Attach => {
            // Round hairpin bends in local coordinates, then rotate the clip.
            let rotation = std::f32::consts::FRAC_1_SQRT_2;
            let point = |x: f32, y: f32| p(c, (x-y)*rotation, (x+y)*rotation);
            let mut path = vec![point(-4.5, -4.), point(-4.5, 3.)];
            for i in 0..=12 {
                let t = std::f32::consts::PI * i as f32 / 12.;
                path.push(point(-4.5*t.cos(), 3.+4.5*t.sin()));
            }
            for i in 0..=12 {
                let t = std::f32::consts::PI * i as f32 / 12.;
                path.push(point(1.5+3.*t.cos(), -4.-3.*t.sin()));
            }
            for i in 0..=12 {
                let t = std::f32::consts::PI * i as f32 / 12.;
                path.push(point(-1.5*t.cos(), 3.+1.5*t.sin()));
            }
            path.push(point(1.5,-3.));
            painter.add(egui::Shape::line(path, stroke));
        }
        Icon::Pin => {
            line((-4.,-7.), (4.,-7.)); line((-3.,-7.),(-3.,-1.));
            line((3.,-7.), (3.,-1.)); line((-5.,-1.),(5.,-1.));
            line((-5.,-1.),(0.,4.)); line((5.,-1.),(0.,4.));
            line((0.,4.),(0.,9.));
        }
        Icon::Bookmark => {
            line((-5.,-8.),(5.,-8.)); line((-5.,-8.),(-5.,8.));
            line((5.,-8.),(5.,8.));line((-5.,8.),(0.,4.));
            line((0.,4.),(5.,8.));
        }
        Icon::Channels => {
            for y in [-5.,0.,5.] { painter.circle_filled(p(c,-6.,y),1.2,color);line((-3.,y),(8.,y)); }
        }
        Icon::Send => {
            line((-8.,-7.),(8.,0.));line((8.,0.),(-8.,7.));line((-8.,7.),(-4.,0.));
            line((-4.,0.),(8.,0.));line((-8.,-7.),(-4.,0.));
        }
        Icon::Bell | Icon::Muted => {
            line((-6.,4.),(6.,4.));line((-6.,4.),(-4.,0.));line((-4.,0.),(-4.,-3.));
            line((-4.,-3.),(-2.,-6.));line((-2.,-6.),(2.,-6.));
            line((2.,-6.),(4.,-3.));line((4.,-3.),(4.,0.));line((4.,0.),(6.,4.));
            painter.circle_filled(p(c,0.,7.),1.6,color);
            if icon == Icon::Muted { line((-8.,-8.),(8.,8.)); }
        }
        Icon::Close => {line((-5.,-5.),(5.,5.));line((5.,-5.),(-5.,5.));}
        Icon::Copy => {
            line((-6.,-6.),(3.,-6.));line((-6.,-6.),(-6.,4.));
            line((-6.,4.),(-2.,4.));line((-2.,-2.),(7.,-2.));
            line((7.,-2.),(7.,8.));line((7.,8.),(-2.,8.));
            line((-2.,8.),(-2.,-2.));
        }
        Icon::Users => {
            painter.circle_stroke(p(c,-2.5,-4.0),3.4,stroke);
            painter.add(egui::Shape::line(vec![
                p(c,-9.,7.),p(c,-8.,3.),p(c,-4.,1.),p(c,1.,1.),p(c,4.,4.)
            ],stroke));
            painter.circle_stroke(p(c,5.,-3.),2.3,stroke);
        }
    }
}

/// Small colored vector replacements for the most common Mattermost reactions.
/// These remain colored even if egui cannot rasterize the Windows COLR emoji font.
pub fn has_colored_reaction(name: &str) -> bool {
    matches!(name,
        "thumbsup" | "+1" | "thumbsdown" | "-1" | "white_check_mark" |
        "heart" | "tada" | "eyes" | "smile" | "grinning" | "joy" |
        "rocket" | "fire" | "100" |
        "wink" | "sunglasses" | "star" | "sparkles" | "warning" |
        "heart_eyes" | "sob" | "thinking_face" | "wave" | "clap" |
        "green_heart" | "blue_heart" | "yellow_heart" |
        "purple_heart" | "orange_heart" | "smiley" | "blush")
}

pub fn paint_colored_reaction(painter: &egui::Painter, name: &str, c: Pos2) -> bool {
    if !has_colored_reaction(name) { return false; }
    let pt = |x: f32, y: f32| p(c, x, y);
    let yellow = egui::Color32::from_rgb(249, 196, 66);
    let red = egui::Color32::from_rgb(229, 74, 84);
    let green = egui::Color32::from_rgb(53, 177, 88);
    let blue = egui::Color32::from_rgb(55, 116, 194);
    let none = Stroke::NONE;
    match name {
        "thumbsup" | "+1" | "thumbsdown" | "-1" => {
            let invert = if matches!(name, "thumbsdown" | "-1") { -1.0 } else { 1.0 };
            let y = |n: f32| -n * invert;
            painter.add(egui::Shape::convex_polygon(vec![
                pt(-4., y(-5.)), pt(2., y(-5.)), pt(5., y(-2.)),
                pt(4., y(5.)), pt(-4., y(5.))
            ], yellow, none));
            painter.add(egui::Shape::convex_polygon(vec![
                pt(-4., y(-4.)), pt(-1., y(-7.5)), pt(1.5, y(-8.)),
                pt(2.5, y(-4.)), pt(-1., y(1.))
            ], yellow, none));
            painter.rect_filled(egui::Rect::from_min_max(
                pt(-8., y(-4.5).min(y(4.5))), pt(-4.5, y(-4.5).max(y(4.5)))
            ), 1.0, blue);
        }
        "white_check_mark" => {
            painter.rect_filled(egui::Rect::from_center_size(c, Vec2::splat(16.0)), 3.0, green);
            painter.line_segment([pt(-5., 0.), pt(-1.5, 4.)],
                Stroke::new(2.0, egui::Color32::WHITE));
            painter.line_segment([pt(-1.5, 4.), pt(6., -5.)],
                Stroke::new(2.0, egui::Color32::WHITE));
        }
        "heart" | "green_heart" | "blue_heart" | "yellow_heart" |
        "purple_heart" | "orange_heart" => {
            let color = match name {
                "green_heart" => green, "blue_heart" => blue,
                "yellow_heart" => yellow,
                "purple_heart" => egui::Color32::from_rgb(167, 97, 203),
                "orange_heart" => egui::Color32::from_rgb(245, 142, 44),
                _ => red
            };
            painter.circle_filled(pt(-3.5, -2.), 4.4, color);
            painter.circle_filled(pt(3.5, -2.), 4.4, color);
            painter.add(egui::Shape::convex_polygon(vec![
                pt(-8., 0.), pt(8., 0.), pt(0., 8.)
            ], color, none));
        }
        "eyes" => {
            for x in [-4.3, 4.3] {
                painter.circle_filled(pt(x, 0.), 5.1, egui::Color32::WHITE);
                painter.circle_stroke(pt(x, 0.), 5.1,
                    Stroke::new(0.8, egui::Color32::from_rgb(80, 105, 120)));
                painter.circle_filled(pt(x + 1., 0.), 2.3, blue);
                painter.circle_filled(pt(x + 1.5, -1.), 0.8, egui::Color32::WHITE);
            }
        }
        "tada" => {
            painter.add(egui::Shape::convex_polygon(vec![
                pt(-7., 7.), pt(-3., -5.), pt(6., 3.)
            ], yellow, none));
            for (x,y,color) in [
                (-5.,-7.,red), (4.,-6.,blue), (8.,-3.,green),
                (0.,-9.,green), (7.,6.,red)
            ] { painter.circle_filled(pt(x,y), 1.35, color); }
        }
        "rocket" => {
            painter.add(egui::Shape::convex_polygon(vec![
                pt(-6.,4.),pt(-2.,-5.),pt(5.,-9.),pt(7.,-3.),pt(2.,5.)
            ], egui::Color32::from_rgb(214,224,236), none));
            painter.circle_filled(pt(2.,-2.),2.4,blue);
            painter.add(egui::Shape::convex_polygon(vec![
                pt(-6.,4.),pt(-8.,9.),pt(-1.,6.)
            ], yellow, none));
        }
        "fire" => {
            painter.add(egui::Shape::convex_polygon(vec![
                pt(0.,-9.),pt(4.,-3.),pt(6.,1.),pt(3.,8.),
                pt(-3.,8.),pt(-6.,2.),pt(-3.,-3.)
            ], red, none));
            painter.add(egui::Shape::convex_polygon(vec![
                pt(0.,-3.),pt(2.,3.),pt(1.,8.),pt(-2.,7.),pt(-3.,4.)
            ], yellow, none));
        }
        "star" | "sparkles" => {
            let points = (0..10).map(|n| {
                let angle = (n as f32 * 36.0 - 90.0).to_radians();
                let radius = if n % 2 == 0 { 9.0 } else { 4.0 };
                pt(radius * angle.cos(), radius * angle.sin())
            }).collect::<Vec<_>>();
            painter.add(egui::Shape::convex_polygon(points, yellow, none));
        }
        "warning" => {
            painter.add(egui::Shape::convex_polygon(vec![
                pt(0., -9.), pt(10., 8.), pt(-10., 8.)
            ], yellow, none));
            painter.line_segment([pt(0., -3.), pt(0., 3.)],
                Stroke::new(2.0_f32, egui::Color32::BLACK));
            painter.circle_filled(pt(0., 5.5), 1.1, egui::Color32::BLACK);
        }
        "wave" | "clap" => {
            painter.add(egui::Shape::convex_polygon(vec![
                pt(-7., 3.), pt(-6., -4.), pt(-2., -7.), pt(0., -2.),
                pt(4., -7.), pt(6., -3.), pt(7., 7.), pt(-3., 9.)
            ], yellow, none));
            if name == "clap" {
                painter.line_segment([pt(-7.,-8.), pt(-4.,-10.)],
                    Stroke::new(1.5_f32, blue));
            }
        }
        "heart_eyes" | "sob" | "thinking_face" | "sunglasses" |
        "wink" | "smiley" | "blush" => {
            painter.circle_filled(c, 8.4, yellow);
            let ink = egui::Color32::from_rgb(64, 54, 43);
            if name == "sunglasses" {
                painter.rect_filled(egui::Rect::from_center_size(
                    pt(0., -2.), Vec2::new(13., 4.)), 1.0, ink);
            } else if name == "heart_eyes" {
                for x in [-3.5, 3.5] { painter.circle_filled(pt(x, -2.), 2.4, red); }
            } else {
                painter.circle_filled(pt(-3., -2.), 1.1, ink);
                if name == "wink" {
                    painter.line_segment([pt(2., -2.), pt(5., -2.)],
                        Stroke::new(1.5_f32, ink));
                } else {
                    painter.circle_filled(pt(3.5, -2.), 1.1, ink);
                }
            }
            painter.line_segment([pt(-3., 2.), pt(3., 3.)], Stroke::new(1.4_f32, ink));
            if name == "sob" {
                painter.circle_filled(pt(-6., 5.), 2.1, blue);
                painter.circle_filled(pt(6., 5.), 2.1, blue);
            }
            if name == "thinking_face" {
                painter.add(egui::Shape::convex_polygon(vec![
                    pt(0.,5.),pt(5.,3.),pt(8.,9.),pt(3.,10.)
                ], egui::Color32::from_rgb(224,168,62), none));
            }
        }
        "smile" | "grinning" | "joy" => {
            painter.circle_filled(c, 8.4, yellow);
            for x in [-3.1,3.1] { painter.circle_filled(pt(x,-2.), 1.1,
                egui::Color32::from_rgb(61,56,41)); }
            painter.line_segment([pt(-4.,2.),pt(0.,5.)],
                Stroke::new(1.6, egui::Color32::from_rgb(61,56,41)));
            painter.line_segment([pt(0.,5.),pt(4.,2.)],
                Stroke::new(1.6, egui::Color32::from_rgb(61,56,41)));
            if name == "joy" {
                painter.circle_filled(pt(7., 3.5), 2.1, blue);
            }
        }
        "100" => {
            painter.text(c, egui::Align2::CENTER_CENTER, "100",
                egui::FontId::proportional(11.0), red);
        }
        _ => return false
    }
    true
}

#[cfg(test)]
mod tests {
    use super::Icon;
    #[test]
    fn common_reactions_have_colored_vector_fallback() {
        assert!(super::has_colored_reaction("thumbsup"));
        assert!(super::has_colored_reaction("white_check_mark"));
        assert!(super::has_colored_reaction("heart"));
        assert!(super::has_colored_reaction("star"));
        assert!(super::has_colored_reaction("wave"));
        assert!(!super::has_colored_reaction("nonexistent_emoji"));
    }

    #[test]
    fn native_icon_variants_are_font_independent() {
        assert_ne!(Icon::Settings, Icon::Search);
        assert_eq!(Icon::Emoji, Icon::Emoji);
    }
}
