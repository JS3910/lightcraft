//! A second look at a face box: does the detector still see a face when shown the box alone?
//!
//! Over a whole photo the detector sometimes boxes things that are no faces, or faces nobody could recognise. Shown just the
//! box with some room around it, at a size it finds faces at easily, it is sure of a real face and not of the rest. The box is
//! cut out at twice its longer side, with black where that reaches past the photo, and fitted to half of the network's input
//! (320 of YuNet's 640 pixels): an ordinary face is then about 160 pixels high, whatever its size in the photo.
//!
//! The detector knows upright faces best, so when it found the face in the photo the cut-out is turned upright by the landmarks it
//! gave ([`lean`]). A cut-out it is not sure of ([`TURN_BELOW`]) is also shown turned by one, two and three quarters, since those
//! landmarks are not always right, and the [`score`] is the mean of the first look and the best one: a clear face that is
//! not upright scores better for it, a thing that is no face the way round it is seldom does.

use crate::align::{Rgb, TEMPLATE_112, fit_similarity};
use crate::yunet::{DetectError, Detector, Face, Options, Prepared};

/// An upright look below this score is followed by looks at the cut-out turned round.
pub const TURN_BELOW: f32 = 0.8;
/// The cut-out's side, in longer sides of the box.
const ROOM: f64 = 2.0;
/// The part of the network's input the cut-out is fitted to.
const SHARE: f32 = 0.5;
/// The smallest cut-out, in pixels of the photo.
const MIN_SIDE: usize = 8;
/// How much a detection must overlap the box (intersection over union) to be the face in it.
pub const SAME_FACE: f32 = 0.3;
/// A face that leans less than this (degrees) is shown as it is.
const UPRIGHT: f64 = 5.0;
/// The most pixels a side a cut-out turned upright is made at (it is fitted to half of that).
const LEANING_SIDE: usize = 640;

/// What a second look asks of the detector: unsure detections too, since how sure it is is the answer.
pub fn options() -> Options {
    Options { score: 0.3, ..Options::default() }
}

/// How far the picture has to be turned (degrees, clockwise) for the face with these landmarks (in pixels) to be upright; 0 when
/// they do not say.
pub fn lean(landmarks: &[(f32, f32); 5]) -> f64 {
    fit_similarity(landmarks, &TEMPLATE_112).map_or(0.0, |m| f64::from(m.a.1).atan2(f64::from(m.a.0)).to_degrees())
}

/// A box cut out of its photo with room around it, for the detector to look at.
pub struct CutOut {
    rgb: Vec<u8>,
    side: usize,
    /// Where the box is in the cut-out, in fractions of its side: left, top, right, bottom.
    expected: [f32; 4],
}

impl CutOut {
    /// The box `bounds` (left, top, right, bottom in pixels of `img`) cut out; `None` for a box that is not one.
    pub fn new(img: &Rgb, bounds: (f64, f64, f64, f64)) -> Option<CutOut> {
        let (x0, y0, x1, y1) = bounds;
        if ![x0, y0, x1, y1].iter().all(|v| v.is_finite())
            || x1 <= x0
            || y1 <= y0
            || img.data.len() != img.width.checked_mul(img.height)?.checked_mul(3)?
        {
            return None;
        }
        // (a box can lie partly outside its photo, but no bigger a square than twice the photo has anything to show)
        let most = img.width.max(img.height).saturating_mul(2).max(MIN_SIDE);
        let side = ((ROOM * (x1 - x0).max(y1 - y0)).round() as usize).clamp(MIN_SIDE, most);
        let corner = |a: f64, b: f64| ((a + b - side as f64) / 2.0).round();
        let (left, top) = (corner(x0, x1), corner(y0, y1));
        let mut rgb = vec![0u8; side.checked_mul(side)?.checked_mul(3)?];
        // the columns of the cut-out that lie in the photo
        let from = (-left).clamp(0.0, side as f64) as usize;
        let to = (img.width as f64 - left).clamp(0.0, side as f64) as usize;
        for (y, row) in rgb.chunks_exact_mut(side * 3).enumerate() {
            let sy = top + y as f64;
            if to <= from || sy < 0.0 || sy >= img.height as f64 {
                continue;
            }
            let start = (sy as usize * img.width + (left + from as f64) as usize) * 3;
            if let (Some(out), Some(src)) = (row.get_mut(from * 3..to * 3), img.data.get(start..start + (to - from) * 3)) {
                out.copy_from_slice(src);
            }
        }
        let at = |v: f64, origin: f64| ((v - origin) / side as f64) as f32;
        Some(CutOut { rgb, side, expected: [at(x0, left), at(y0, top), at(x1, left), at(y1, top)] })
    }

    /// The box `bounds` cut out with the picture turned by `lean` degrees clockwise about its middle ([`lean`]), so that the face is
    /// upright; as [`CutOut::new`] when it hardly leans.
    pub fn upright(img: &Rgb, bounds: (f64, f64, f64, f64), lean: f64) -> Option<CutOut> {
        let plain = CutOut::new(img, bounds)?;
        if !lean.is_finite() || lean.abs() < UPRIGHT {
            return Some(plain);
        }
        let (x0, y0, x1, y1) = bounds;
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let n = plain.side.min(LEANING_SIDE);
        let step = plain.side as f64 / n as f64;
        let (sin, cos) = lean.to_radians().sin_cos();
        let (w, h) = (img.width as f64, img.height as f64);
        let mut rgb = Vec::with_capacity(n * n * 3);
        for v in 0..n {
            for u in 0..n {
                let (dx, dy) = ((u as f64 + 0.5 - n as f64 / 2.0) * step, (v as f64 + 0.5 - n as f64 / 2.0) * step);
                // (turned back to where it is in the photo, whose pixel centres are at the halves)
                let (x, y) = (cx + dx * cos + dy * sin, cy - dx * sin + dy * cos);
                let inside = x >= 0.0 && y >= 0.0 && x < w && y < h;
                let px = if inside { img.sample((x - 0.5) as f32, (y - 0.5) as f32) } else { [0.0; 3] };
                rgb.extend(px.map(|c| c.round().clamp(0.0, 255.0) as u8));
            }
        }
        // the box lies the other way when the picture is turned by about a quarter
        let on_its_side = (lean / 90.0).round().rem_euclid(2.0) == 1.0;
        let (bw, bh) = if on_its_side { (y1 - y0, x1 - x0) } else { (x1 - x0, y1 - y0) };
        let half = |d: f64| (d / plain.side as f64 / 2.0) as f32;
        let expected = [0.5 - half(bw), 0.5 - half(bh), 0.5 + half(bw), 0.5 + half(bh)];
        Some(CutOut { rgb, side: n, expected })
    }

    /// The cut-out turned a quarter clockwise.
    pub fn turned(&self) -> CutOut {
        let n = self.side;
        let mut rgb = Vec::with_capacity(self.rgb.len());
        for y in 0..n {
            for x in 0..n {
                let at = ((n - 1 - x) * n + y) * 3;
                rgb.extend_from_slice(self.rgb.get(at..at + 3).unwrap_or(&[0; 3]));
            }
        }
        let [x0, y0, x1, y1] = self.expected;
        CutOut { rgb, side: n, expected: [1.0 - y1, x0, 1.0 - y0, x1] }
    }

    /// The cut-out as `detector`'s input, to be run with [`options`].
    pub fn prepare(&self, detector: &Detector) -> Result<Prepared, DetectError> {
        detector.prepare_share(&self.rgb, self.side, self.side, SHARE)
    }

    /// How sure the detector is of the face in the box, given what it found in the cut-out: the best detection where the box is,
    /// 0 when there is none.
    pub fn sureness(&self, found: &[Face]) -> f32 {
        let [x0, y0, x1, y1] = self.expected;
        let same = |f: &&Face| {
            let inter = (f.x1.min(x1) - f.x0.max(x0)).max(0.0) * (f.y1.min(y1) - f.y0.max(y0)).max(0.0);
            let union = (f.x1 - f.x0) * (f.y1 - f.y0) + (x1 - x0) * (y1 - y0) - inter;
            union > 0.0 && inter / union >= SAME_FACE
        };
        found.iter().filter(same).map(|f| f.score).fold(0.0, f32::max)
    }
}

/// The score of a box: `upright`, how sure the detector is of the cut-out turned upright, or when the cut-out was looked at
/// `turned` by quarters too, the mean of that and the best of all looks.
pub fn score(upright: f32, turned: &[f32]) -> f32 {
    if turned.is_empty() { upright } else { (upright + turned.iter().copied().fold(upright, f32::max)) / 2.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box at the corner of its photo: the cut-out has the box in its middle, black where there is no photo, and four quarter
    /// turns bring it back.
    #[test]
    fn a_cut_out_has_the_box_in_its_middle_and_turns_with_it() {
        let (w, h) = (100usize, 60usize);
        let data = vec![200u8; w * h * 3];
        let img = Rgb { data: &data, width: w, height: h };
        // 20 wide, 10 high, partly outside at the left
        let cut = CutOut::new(&img, (-5.0, 20.0, 15.0, 30.0)).unwrap();
        let mid = |e: [f32; 4]| ((e[0] + e[2]) / 2.0, (e[1] + e[3]) / 2.0);
        let (x, y) = mid(cut.expected);
        assert!((x - 0.5).abs() < 0.03 && (y - 0.5).abs() < 0.03, "{:?}", cut.expected);
        assert!(cut.rgb[0] == 0 && cut.rgb.ends_with(&[200, 200, 200]), "black outside the photo, the photo inside");
        let wide = |e: [f32; 4]| e[2] - e[0] > e[3] - e[1];
        let quarter = cut.turned();
        assert!(wide(cut.expected) && !wide(quarter.expected), "the box turns with the picture");
        assert_eq!(&quarter.rgb[(cut.side - 1) * 3..cut.side * 3], &[0; 3], "the black left side is on top now");
        let round = quarter.turned().turned().turned();
        assert!(round.rgb == cut.rgb && round.expected.iter().zip(cut.expected).all(|(a, b)| (a - b).abs() < 1e-5));
    }

    /// The template's face lying on its right side is found to lean, and the cut-out puts its top back on top.
    #[test]
    fn a_leaning_face_is_cut_out_upright() {
        // (the picture turned a quarter clockwise: up is right now)
        let lying = TEMPLATE_112.map(|(x, y)| (112.0 - y, x));
        assert!(lean(&TEMPLATE_112).abs() < 0.01);
        assert!((lean(&lying) + 90.0).abs() < 0.1, "turned back by a quarter: {}", lean(&lying));
        assert_eq!(lean(&[(3.0, 3.0); 5]), 0.0);
        // bright on the right, where the top of the head is
        let (w, h) = (112usize, 112usize);
        let data: Vec<u8> = (0..w * h).flat_map(|i| [if i % w >= w / 2 { 250 } else { 20 }; 3]).collect();
        let img = Rgb { data: &data, width: w, height: h };
        let bounds = (30.0, 40.0, 80.0, 72.0);
        let cut = CutOut::upright(&img, bounds, lean(&lying)).unwrap();
        let at = |x: usize, y: usize| cut.rgb[(y * cut.side + x) * 3];
        let (mid, quarter) = (cut.side / 2, cut.side / 4);
        assert!(at(mid, quarter) > 200 && at(mid, cut.side - quarter) < 60, "the top of the head is on top");
        assert!(cut.expected[2] - cut.expected[0] < cut.expected[3] - cut.expected[1], "and the box stands");
        assert!(CutOut::upright(&img, bounds, 1.0).unwrap().rgb == CutOut::new(&img, bounds).unwrap().rgb, "hardly leaning");
        assert!(CutOut::upright(&img, bounds, f64::NAN).is_some());
    }

    #[test]
    fn only_a_detection_where_the_box_is_counts() {
        let data = vec![9u8; 50 * 50 * 3];
        let img = Rgb { data: &data, width: 50, height: 50 };
        let cut = CutOut::new(&img, (10.0, 10.0, 30.0, 30.0)).unwrap();
        let at = |x0: f32, y0: f32, side: f32, score| Face { x0, y0, x1: x0 + side, y1: y0 + side, score, landmarks: [(0.0, 0.0); 5] };
        assert_eq!(cut.sureness(&[at(0.0, 0.0, 0.2, 0.9)]), 0.0, "a face beside the box");
        assert_eq!(cut.sureness(&[at(0.0, 0.0, 0.2, 0.9), at(0.25, 0.25, 0.5, 0.4), at(0.3, 0.3, 0.5, 0.6)]), 0.6);
        assert_eq!(cut.sureness(&[]), 0.0);
        // boxes and photos that make no sense have no cut-out, and one far outside its photo is not a big one
        for bad in [(f64::NAN, 0.0, 5.0, 5.0), (5.0, 5.0, 5.0, 9.0), (9.0, 5.0, 2.0, 9.0), (0.0, 0.0, f64::INFINITY, 5.0)] {
            assert!(CutOut::new(&img, bad).is_none(), "{bad:?}");
        }
        assert!(CutOut::new(&Rgb { data: &data[..7], width: 50, height: 50 }, (1.0, 1.0, 5.0, 5.0)).is_none());
        assert!(CutOut::new(&img, (-1e9, -1e9, 1e9, 1e9)).is_some_and(|c| c.side <= 100));
        assert!(CutOut::new(&img, (1e9, 1e9, 1e9 + 9.0, 1e9 + 9.0)).is_some_and(|c| c.rgb.iter().all(|v| *v == 0)));
    }
}
