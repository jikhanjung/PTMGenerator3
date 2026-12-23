//! The dome's LED geometry.
//!
//! The fit wants a unit vector per shot, pointing from the specimen towards the light that
//! was on. The dome is described in polar coordinates instead, so this is the conversion.

/// One `[theta, phi]` pair per LED, in degrees, in the order the controller lights them.
/// theta is the angle down from vertical, phi the azimuth around the dome. Measured from the
/// physical rig; do not reorder without re-measuring, because the index *is* the LED number.
#[rustfmt::skip]
pub const POLAR_LIGHT_LIST: [[i32; 2]; 50] = [
    [85, 330], [84, 108], [83, 245], [82, 23], [81, 160], [80, 298], [79, 76], [78, 213], [77, 351], [76, 128],
    [75, 266], [74, 43], [73, 181], [71, 318], [70, 96], [69, 233], [68, 11], [67, 148], [66, 286], [65, 63],
    [64, 201], [62, 338], [61, 116], [60, 253], [59, 31], [58, 168], [56, 306], [55, 83], [54, 221], [52, 358],
    [51, 136], [50, 273], [48, 51], [47, 188], [46, 326], [44, 103], [43, 241], [41, 18], [39, 156], [38, 293],
    [36, 71], [34, 208], [32, 346], [30, 123], [28, 261], [26, 38], [23, 176], [21, 313], [17, 91], [13, 228],
];

pub const LED_COUNT: usize = POLAR_LIGHT_LIST.len();

/// The polar table as unit vectors, in LED order.
///
/// `azimuth_adjustment` turns the whole dome about the vertical axis, in degrees, to line
/// LED #1 up with how the specimen is sitting. Elevation is unaffected.
pub fn light_vectors(azimuth_adjustment: i32) -> Vec<[f64; 3]> {
    POLAR_LIGHT_LIST
        .iter()
        .map(|&[theta, phi]| {
            let azimuth = f64::from(phi - 90 + azimuth_adjustment - 180).to_radians();
            let theta = f64::from(theta).to_radians();
            [
                azimuth.cos() * theta.sin(),
                azimuth.sin() * theta.sin(),
                theta.cos(),
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn the_directions_are_distinct() {
        let distinct: std::collections::HashSet<_> = POLAR_LIGHT_LIST.iter().collect();
        assert_eq!(distinct.len(), 50);
    }

    proptest! {
        #[test]
        fn unit_vectors_above_the_horizon_at_the_measured_elevation(a in -3600..3600) {
            for (&[theta, _], [x, y, z]) in POLAR_LIGHT_LIST.iter().zip(light_vectors(a)) {
                prop_assert!(close(x * x + y * y + z * z, 1.0));
                prop_assert!(close(z, f64::from(theta).to_radians().cos()));
                prop_assert!(z > 0.0);
            }
        }

        #[test]
        fn an_adjustment_is_a_rotation_about_the_vertical_axis(a in -3600..3600, extra in -3600..3600) {
            let (sin, cos) = f64::from(extra).to_radians().sin_cos();
            for (p, q) in light_vectors(a).iter().zip(light_vectors(a + extra)) {
                prop_assert!(close(q[0], p[0] * cos - p[1] * sin));
                prop_assert!(close(q[1], p[0] * sin + p[1] * cos));
                prop_assert!(close(q[2], p[2]));
            }
        }
    }
}
