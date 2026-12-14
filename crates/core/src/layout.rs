//! Positions of everything in the top bar, in physical pixels.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab(usize),
    Back,
    Forward,
    Reload,
    Address,
    Minimize,
    Maximize,
    Close,
    /// Empty title-bar space: drags the window.
    Drag,
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChromeLayout {
    pub tabs: Vec<Rect>,
    pub back: Rect,
    pub forward: Rect,
    pub reload: Rect,
    pub address: Rect,
    pub minimize: Rect,
    pub maximize: Rect,
    pub close: Rect,
    pub strip_height: i32,
    /// Where the page starts.
    pub height: i32,
}

const STRIP: f32 = 40.0;
const TOOLBAR: f32 = 44.0;
const CAPTION_BUTTON: f32 = 46.0;
const TAB_MAX: f32 = 240.0;
const DRAG_SPACE: f32 = 40.0;

pub fn chrome_layout(width: i32, scale: f32, tabs: usize) -> ChromeLayout {
    let px = |v: f32| (v * scale).round() as i32;
    let strip = px(STRIP);
    let caption = px(CAPTION_BUTTON);
    let button = |from_right: i32| Rect { x: width - caption * from_right, y: 0, w: caption, h: strip };

    let left = px(8.0);
    let gap = px(4.0);
    let tabs_end = width - caption * 3 - px(DRAG_SPACE);
    let count = tabs.max(1) as i32;
    let tab_w = ((tabs_end - left - gap * (count - 1)) / count).clamp(0, px(TAB_MAX));
    let tab_top = px(6.0);
    let tab = |i: usize| Rect { x: left + i as i32 * (tab_w + gap), y: tab_top, w: tab_w, h: strip - tab_top };

    let size = px(32.0);
    let top = strip + (px(TOOLBAR) - size) / 2;
    let nav = |i: i32| Rect { x: left + i * (size + gap), y: top, w: size, h: size };
    let address_x = nav(3).x + gap;
    ChromeLayout {
        tabs: (0..tabs).map(tab).collect(),
        back: nav(0),
        forward: nav(1),
        reload: nav(2),
        address: Rect { x: address_x, y: top, w: (width - address_x - left).max(0), h: size },
        minimize: button(3),
        maximize: button(2),
        close: button(1),
        strip_height: strip,
        height: strip + px(TOOLBAR),
    }
}

impl ChromeLayout {
    pub fn hit(&self, x: i32, y: i32) -> Hit {
        for (r, hit) in [
            (self.close, Hit::Close),
            (self.maximize, Hit::Maximize),
            (self.minimize, Hit::Minimize),
            (self.back, Hit::Back),
            (self.forward, Hit::Forward),
            (self.reload, Hit::Reload),
            (self.address, Hit::Address),
        ] {
            if r.contains(x, y) {
                return hit;
            }
        }
        if let Some(i) = self.tabs.iter().position(|r| r.contains(x, y)) {
            return Hit::Tab(i);
        }
        if (0..self.strip_height).contains(&y) { Hit::Drag } else { Hit::Nothing }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_overlaps_at_any_size_or_scale() {
        for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
            for width_dip in [420, 600, 1280, 3840] {
                for tabs in [1, 5] {
                    let l = chrome_layout((width_dip as f32 * scale) as i32, scale, tabs);
                    for pair in l.tabs.windows(2) {
                        assert!(pair[0].right() <= pair[1].x);
                    }
                    let last = l.tabs.last().unwrap();
                    assert!(last.right() < l.minimize.x, "tab under buttons: {width_dip} {scale} {tabs}");
                    assert!(last.w > 0);
                    assert!(l.address.w > 0 && l.reload.right() <= l.address.x);
                    assert_eq!(l.close.right(), (width_dip as f32 * scale) as i32);
                }
            }
        }
    }

    #[test]
    fn hits() {
        let l = chrome_layout(1280, 1.0, 1);
        assert_eq!(l.hit(1279, 0), Hit::Close, "the screen corner must close a maximised window");
        assert_eq!(l.hit(20, 20), Hit::Tab(0));
        assert_eq!(l.hit(700, 20), Hit::Drag);
        assert_eq!(l.hit(l.address.x + 5, l.address.y + 5), Hit::Address);
        assert_eq!(l.hit(700, 500), Hit::Nothing);
    }

    #[test]
    fn tiny_windows_do_not_panic() {
        chrome_layout(0, 1.0, 1);
        chrome_layout(100, 2.0, 50).hit(50, 10);
    }
}
