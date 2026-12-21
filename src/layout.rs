use super::*;
pub fn free(area: Rect, video: Option<Rect>) -> Rect {
    let Some(block) = video.map(|v| v.expand(8.)).filter(|v| v.intersects(area)) else {
        return area;
    };
    let mut left = area;
    left.max.x = block.left().max(area.left());
    let mut right = area;
    right.min.x = block.right().min(area.right());
    if left.width() >= right.width() {
        left
    } else {
        right
    }
}
pub fn avoid(ui: &mut Ui, video: Option<Rect>, height: f32, render: impl FnOnce(&mut Ui, bool)) {
    let all = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), height));
    let safe = free(all, video);
    if safe == all {
        render(ui, false);
        return;
    }
    let mut region = safe;
    if safe.width() < 170. {
        region = all.translate(vec2(0., video.unwrap().bottom() + 10. - all.top()));
    }
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(region)
            .layout(Layout::top_down(Align::Min)),
        |child| {
            child.set_clip_rect(ui_clip(child.clip_rect(), region));
            child.set_width(region.width());
            render(child, true);
        },
    );
}
fn ui_clip(mut clip: Rect, region: Rect) -> Rect {
    clip.min.x = clip.min.x.max(region.left());
    clip.max.x = clip.max.x.min(region.right());
    clip
}

pub fn progress(ui: &mut Ui, pos: &mut f32, len: f32, enabled: bool) -> Response {
    let (r, response) = ui.allocate_exact_size(
        vec2(ui.spacing().slider_width, ui.spacing().interact_size.y),
        if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let rail = r.shrink2(vec2(8., 0.));
    if let Some(p) = response.interact_pointer_pos() {
        if enabled && (response.clicked() || response.dragged() || response.drag_stopped()) {
            *pos = ((p.x - rail.left()) / rail.width()).clamp(0., 1.) * len;
        }
    }
    let center = pos2(
        rail.left() + rail.width() * (*pos / len).clamp(0., 1.),
        rail.center().y,
    );
    let paint = ui.painter();
    let style = ui.style().interact(&response);
    paint.line_segment(
        [rail.left_center(), rail.right_center()],
        Stroke::new(6_f32, ui.visuals().widgets.inactive.bg_fill),
    );
    paint.line_segment(
        [rail.left_center(), center],
        Stroke::new(6_f32, ui.visuals().selection.bg_fill),
    );
    paint.circle(
        center,
        if response.hovered() { 8. } else { 7. },
        style.bg_fill,
        style.fg_stroke,
    );
    response
}

#[test]
fn avoids_only_intersections() {
    let area = Rect::from_min_size(Pos2::ZERO, vec2(900., 200.));
    for x in [0., 300., 600.] {
        let video = Rect::from_min_size(pos2(x, 50.), vec2(300., 300.));
        assert!(!free(area, Some(video)).intersects(video));
        assert_eq!(free(area, Some(video.translate(vec2(0., 250.)))), area);
    }
}
