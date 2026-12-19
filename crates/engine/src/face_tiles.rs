//! Face tiles cut from a raw's embedded preview (issue #1440).
//!
//! A People card's face picture ([`crate::Session::face_job`]) is a small square around the face
//! ([`tile_rect`]).
//! Developing the raw for it reads and demosaics most of a 24–50 MB file for a ~170 px picture; the
//! camera's own JPEG inside the file (read through the planned preview path,
//! [`crate::files::preview_window`], which reads the header and the preview and not the sensor
//! data) usually holds that square at the tile's size already. A [`PreviewCut`] says which preview
//! to read and how large it must be; [`crate::media::RenderJob::run`] tries it before the job's own
//! source and falls back to that source when the preview can't serve.
//!
//! Only a raw that still looks the way it was imported gets one: that is the photo whose grid
//! thumbnail is the same embedded JPEG ([`crate::Session::embedded_thumb_is_final`]). An edited raw
//! needs its edits rendered, which the camera's display-referred JPEG can't take the way the raw
//! does, so it keeps the full develop render.

use lightcraft_geom::Rect;
use lightcraft_raster::Rgba8;
use lightcraft_raster::resample::{Filter, resize};

use crate::media::PreviewLoader;

/// How much smaller than asked an embedded preview may be and still serve a face tile: at least
/// three quarters of the pixels the tile asks for across the face. The square is then enlarged by
/// at most 4⁄3 on its way to the tile, which at a 56–180 pt tile is not visible (the camera's JPEG
/// is sharpened and denoised, so its pixels hold more detail than a binned raw's), and it is the
/// same bound the raw path already accepts for an X-Trans sensor binned 3× for a preview
/// ([`crate::files::bin_factor`]). Below it the tile would look soft: the job's own source renders it.
pub const SOFT_LIMIT: f64 = 0.75;

/// Largest relative difference between the preview's and the photo's aspect ratios: a preview of
/// another shape (letterboxed, 16:9 from a 3:2 sensor, a 4:3 sensor's 3:2 JPEG) does not show the
/// same frame, and the face box would land beside the face. Real previews of the same frame differ
/// by rounding only (Sony A7S III: 1616 × 1080 against 4240 × 2832, 0.06 %).
const ASPECT_TOLERANCE: f64 = 0.02;

/// The room a face tile leaves around the face box on each side, as a share of the box's longer side: just enough that
/// the box's edge does not touch the tile's.
pub const MARGIN: f64 = 0.04;

/// The part of a `w` × `h` frame (pixels) a face tile shows: the face box `face` with [`MARGIN`] around it, widened across
/// its shorter side to a square, centred on the face as far as the frame allows. It never reaches into another face box
/// (`others`) unless the face box itself overlaps that one: where a neighbour leaves too little room the part stays
/// narrower than a square (the tile shows it with bars at the sides), so that a tile shows one face. Boxes that are not
/// finite, or have no area, are left out; a face box that is not finite gives the largest square in the middle.
pub fn tile_rect(face: Rect, others: &[Rect], w: f64, h: f64) -> Rect {
    let (w, h) = (if w.is_finite() { w.max(1.0) } else { 1.0 }, if h.is_finite() { h.max(1.0) } else { 1.0 });
    let finite = |r: &Rect| [r.x0, r.y0, r.x1, r.y1].iter().all(|v| v.is_finite());
    if !finite(&face) {
        let side = w.min(h);
        let (x0, y0) = ((w - side) / 2.0, (h - side) / 2.0);
        return Rect { x0, y0, x1: x0 + side, y1: y0 + side };
    }
    // the box inside the frame, at least a pixel across
    let axis = |a: f64, b: f64, n: f64| {
        let (a, b) = (a.min(b).clamp(0.0, n), a.max(b).clamp(0.0, n));
        if b - a >= 1.0 {
            (a, b)
        } else {
            let c = ((a + b) / 2.0).clamp(0.5, (n - 0.5).max(0.5));
            ((c - 0.5).max(0.0), (c + 0.5).min(n))
        }
    };
    let ((x0, x1), (y0, y1)) = (axis(face.x0, face.x1, w), axis(face.y0, face.y1, h));
    let side = (x1 - x0).max(y1 - y0) * (1.0 + 2.0 * MARGIN);
    let crosses = |a0: f64, a1: f64, b0: f64, b1: f64| a0 < b1 && b0 < a1;
    // the neighbours the face box does not overlap itself: the tile keeps out of them
    let others: Vec<Rect> = others
        .iter()
        .filter(|o| finite(o) && o.x1 > o.x0 && o.y1 > o.y0 && !(crosses(o.x0, o.x1, x0, x1) && crosses(o.y0, o.y1, y0, y1)))
        .copied()
        .collect();
    // The span along one axis: `len` long, holding `c0..c1`, centred on it, within the frame `0..n` and short of every
    // neighbour that lies across the span `across` on the other axis.
    let span = |c0: f64, c1: f64, len: f64, n: f64, along: &dyn Fn(&Rect) -> (f64, f64), across: &dyn Fn(&Rect) -> bool| {
        let (mut lo, mut hi) = (0.0f64, n);
        for o in others.iter().filter(|o| across(o)) {
            let (a0, a1) = along(o);
            if a1 <= c0 {
                lo = lo.max(a1);
            } else if a0 >= c1 {
                hi = hi.min(a0);
            }
        }
        let len = len.min(hi - lo).max(c1 - c0);
        let start = ((c0 + c1 - len) / 2.0).clamp(lo, (hi - len).max(lo));
        (start, start + len)
    };
    let horizontal = |o: &Rect| (o.x0, o.x1);
    let vertical = |o: &Rect| (o.y0, o.y1);
    // the longer side first, beside the face box itself; then the shorter, beside the span the first one took
    if x1 - x0 >= y1 - y0 {
        let (a0, a1) = span(x0, x1, side, w, &horizontal, &|o| crosses(o.y0, o.y1, y0, y1));
        let (b0, b1) = span(y0, y1, side, h, &vertical, &|o| crosses(o.x0, o.x1, a0, a1));
        Rect { x0: a0, y0: b0, x1: a1, y1: b1 }
    } else {
        let (b0, b1) = span(y0, y1, side, h, &vertical, &|o| crosses(o.x0, o.x1, x0, x1));
        let (a0, a1) = span(x0, x1, side, w, &horizontal, &|o| crosses(o.y0, o.y1, b0, b1));
        Rect { x0: a0, y0: b0, x1: a1, y1: b1 }
    }
}

/// A tile's size in pixels for a part `w` × `h` of the photo: `edge` along its longer side, the other in proportion (a
/// square part gives an `edge` × `edge` tile).
pub fn tile_size(w: f64, h: f64, edge: usize) -> (usize, usize) {
    let edge = edge.max(1);
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) {
        return (edge, edge);
    }
    let short = |a: f64, b: f64| ((edge as f64 * a / b).round() as usize).clamp(1, edge);
    if w >= h { (edge, short(h, w)) } else { (short(w, h), edge) }
}

/// A face tile to cut from the photo's embedded preview.
#[derive(Clone)]
pub struct PreviewCut {
    /// The raw file.
    pub path: String,
    /// Reads its largest embedded preview, display-ready and upright, no larger than the edge given.
    pub loader: PreviewLoader,
    /// The preview's long edge that gives the tile its own size across the face.
    pub want: usize,
    /// The smallest long edge accepted ([`SOFT_LIMIT`] of `want`).
    pub min: usize,
    /// The part around the face ([`tile_rect`]), normalized on the upright photo.
    pub rect: Rect,
    /// The photo's width / height, upright.
    pub aspect: f64,
    /// The tile's edge, pixels.
    pub edge: usize,
}

impl PreviewCut {
    /// The tile, or `None` when the preview can't give it: none could be read (no preview, an
    /// offline or damaged file), it is smaller than [`Self::min`], or it shows another frame.
    pub fn cut(&self) -> Option<Rgba8> {
        let preview = (self.loader)(&self.path, self.want)?;
        self.cut_from(&preview)
    }

    /// [`Self::cut`] from a preview already read.
    pub fn cut_from(&self, img: &Rgba8) -> Option<Rgba8> {
        let (w, h) = (img.width, img.height);
        if w == 0 || h == 0 || w.max(h) < self.min || img.data.len() != w.checked_mul(h)? {
            return None;
        }
        let aspect = w as f64 / h as f64;
        if !(self.aspect.is_finite() && self.aspect > 0.0) || ((aspect - self.aspect) / self.aspect).abs() > ASPECT_TOLERANCE {
            return None;
        }
        let r = self.rect;
        if ![r.x0, r.y0, r.x1, r.y1].iter().all(|v| v.is_finite()) {
            return None;
        }
        // pixel bounds inside the preview (the clamps keep every value in 0..=w / 0..=h)
        let px = |v: f64, n: usize| (v.clamp(0.0, 1.0) * n as f64).round() as usize;
        let (x0, x1, y0, y1) = (px(r.x0, w), px(r.x1, w), px(r.y0, h), px(r.y1, h));
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let edge = self.edge.clamp(1, crate::media::SourceLevel::Thumb.max_edge());
        // (a part narrower than a square, beside another face, keeps its shape: measured before the rounding to pixels,
        // so that a square stays one)
        let (tw, th) =
            tile_size((r.x1.clamp(0.0, 1.0) - r.x0.clamp(0.0, 1.0)) * w as f64, (r.y1.clamp(0.0, 1.0) - r.y0.clamp(0.0, 1.0)) * h as f64, edge);
        let part = img.crop(x0, y0, x1 - x0, y1 - y0).to_linear();
        Some(resize(&part, tw, th, Filter::Mitchell).to_srgb8())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn cut(rect: Rect, aspect: f64, min: usize) -> PreviewCut {
        PreviewCut { path: String::new(), loader: Arc::new(|_, _| None), want: 300, min, rect, aspect, edge: 32 }
    }

    fn picture(w: usize, h: usize) -> Rgba8 {
        let mut img = Rgba8::new(w, h);
        for (i, p) in img.data.iter_mut().enumerate() {
            *p = [(i % w * 255 / w) as u8, (i / w * 255 / h) as u8, 90, 255];
        }
        img
    }

    /// The square comes out the tile's size, from the place the box names.
    #[test]
    fn cuts_the_square_at_the_tiles_size() {
        let img = picture(300, 200);
        let out = cut(Rect { x0: 0.5, y0: 0.5, x1: 0.6, y1: 0.65 }, 1.5, 200).cut_from(&img).unwrap();
        assert_eq!((out.width, out.height), (32, 32));
        // red follows x: the box starts at half the width
        let red = out.data[16 * 32 + 16][0];
        assert!((125..=160).contains(&red), "{red}");
    }

    fn holds(outer: &Rect, inner: &Rect) -> bool {
        outer.x0 <= inner.x0 && outer.y0 <= inner.y0 && outer.x1 >= inner.x1 && outer.y1 >= inner.y1
    }

    fn crosses(a: &Rect, b: &Rect) -> bool {
        a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
    }

    /// A face alone is shown by its box made square with a sliver around it, not by a wide view of the photo; at the
    /// frame's edge the square moves inside the frame.
    #[test]
    fn a_face_alone_is_its_box_made_square() {
        let face = Rect { x0: 400.0, y0: 300.0, x1: 500.0, y1: 420.0 };
        let r = tile_rect(face, &[], 1000.0, 800.0);
        assert!(holds(&r, &face), "{r:?}");
        assert!(((r.x1 - r.x0) - (r.y1 - r.y0)).abs() < 1e-9, "square: {r:?}");
        assert!(r.y1 - r.y0 < (face.y1 - face.y0) * 1.2, "close to the box: {r:?}");
        let corner = Rect { x0: 0.0, y0: 700.0, x1: 90.0, y1: 800.0 };
        let r = tile_rect(corner, &[], 1000.0, 800.0);
        assert!(holds(&r, &corner) && r.x0 >= 0.0 && r.y1 <= 800.0, "{r:?}");
        assert!(((r.x1 - r.x0) - (r.y1 - r.y0)).abs() < 1e-9, "square: {r:?}");
    }

    /// Neighbours along either side, or off a corner, are kept out of the tile; one the face box overlaps itself cannot
    /// be, and does not make the tile any smaller.
    #[test]
    fn a_tile_keeps_out_of_the_faces_around_it() {
        let face = Rect { x0: 400.0, y0: 300.0, x1: 500.0, y1: 500.0 };
        let neighbours = [
            Rect { x0: 400.0, y0: 503.0, x1: 500.0, y1: 600.0 },
            Rect { x0: 505.0, y0: 300.0, x1: 600.0, y1: 500.0 },
            Rect { x0: 320.0, y0: 200.0, x1: 395.0, y1: 295.0 },
        ];
        for n in neighbours {
            let r = tile_rect(face, &[n], 1000.0, 1000.0);
            assert!(holds(&r, &face), "{n:?} → {r:?}");
            assert!(!crosses(&r, &n), "into the neighbour: {n:?} → {r:?}");
        }
        let alone = tile_rect(face, &[], 1000.0, 1000.0);
        let overlapping = tile_rect(face, &[Rect { x0: 480.0, y0: 280.0, x1: 560.0, y1: 380.0 }], 1000.0, 1000.0);
        assert_eq!((overlapping.x1 - overlapping.x0, overlapping.y1 - overlapping.y0), (alone.x1 - alone.x0, alone.y1 - alone.y0));
    }

    /// A part narrower than a square comes out narrower than the tile, its longer side the tile's edge, from the preview
    /// as from the develop path.
    #[test]
    fn a_narrow_part_keeps_its_shape() {
        let (w, h) = tile_size(60.0, 100.0, 64);
        assert!(h == 64 && w < h, "{w} × {h}");
        let img = picture(300, 200);
        let out = cut(Rect { x0: 0.5, y0: 0.2, x1: 0.6, y1: 0.7 }, 1.5, 200).cut_from(&img).unwrap();
        assert!(out.height == 32 && out.width < out.height, "{} × {}", out.width, out.height);
    }

    /// A preview too small, of another shape, empty, or a box that is no box: no tile, no panic.
    #[test]
    fn declines_what_it_cannot_cut() {
        let img = picture(300, 200);
        let ok = Rect { x0: 0.4, y0: 0.4, x1: 0.5, y1: 0.55 };
        assert!(cut(ok, 1.5, 301).cut_from(&img).is_none(), "below the soft limit");
        assert!(cut(ok, 16.0 / 9.0, 200).cut_from(&img).is_none(), "another frame");
        assert!(cut(ok, f64::NAN, 200).cut_from(&img).is_none());
        assert!(cut(ok, 0.0, 200).cut_from(&img).is_none());
        assert!(cut(ok, 1.5, 0).cut_from(&Rgba8::new(0, 0)).is_none(), "empty preview");
        let short = Rgba8 { width: 300, height: 200, data: vec![[0; 4]; 10] };
        assert!(cut(ok, 1.5, 0).cut_from(&short).is_none(), "a buffer shorter than its size");
        for bad in [
            Rect { x0: f64::NAN, y0: 0.4, x1: 0.5, y1: 0.5 },
            Rect { x0: 0.5, y0: 0.5, x1: 0.5, y1: 0.5 },
            Rect { x0: 0.6, y0: 0.6, x1: 0.4, y1: 0.4 },
            Rect { x0: 2.0, y0: 2.0, x1: 3.0, y1: 3.0 },
        ] {
            assert!(cut(bad, 1.5, 0).cut_from(&img).is_none(), "{bad:?}");
        }
        // a box past the edges is clamped to the picture
        let edge = cut(Rect { x0: -1.0, y0: -1.0, x1: 0.1, y1: 0.15 }, 1.5, 0).cut_from(&img).unwrap();
        assert_eq!((edge.width, edge.height), (32, 32));
        // and a loader with nothing to give leaves the job to its source
        assert!(cut(ok, 1.5, 0).cut().is_none());
    }
}
