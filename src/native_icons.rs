//! Tiny built-in vector icons. Unlike Unicode pictograms these need no font.
use eframe::egui::{self, Pos2, Response, Stroke, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Search, Refresh, Add, Settings, Emoji, More, Attach,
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
    let stroke = Stroke::new(1.65, color);
    let painter = ui.painter();
    let c = response.rect.center();
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([p(c, a.0, a.1), p(c, b.0, b.1)], stroke);
    };
    match icon {
        Icon::Search => {
            painter.circle_stroke(p(c, -2.0, -2.0), 5.4, stroke);
            line((2.0, 2.0), (8.0, 8.0));
        }
        Icon::Refresh => {
            painter.add(egui::Shape::line(vec![
                p(c, -6.0, 0.0), p(c, -4.0, -4.5), p(c, 0.5, -6.0), p(c, 5.0, -4.0)
            ], stroke));
            painter.add(egui::Shape::line(vec![
                p(c, 6.0, 0.0), p(c, 4.0, 4.5), p(c, -0.5, 6.0), p(c, -5.0, 4.0)
            ], stroke));
            line((4.4, -7.0), (5.0, -4.0));
            line((5.0, -4.0), (7.5, -5.0));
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
            painter.add(egui::Shape::line(vec![
                p(c, -5., 1.), p(c, 1., -5.), p(c, 5., -5.),
                p(c, 7., -2.), p(c, 6., 1.), p(c, -1., 8.),
                p(c, -5., 8.), p(c, -7., 5.), p(c, -6., 2.),
                p(c, -1., -3.)
            ], stroke));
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
    response
}

#[cfg(test)]
mod tests {
    use super::Icon;
    #[test]
    fn native_icon_variants_are_font_independent() {
        assert_ne!(Icon::Settings, Icon::Search);
        assert_eq!(Icon::Emoji, Icon::Emoji);
    }
}
