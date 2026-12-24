//! Local artwork for About. Only decode the selected scene, keeping its filtered
//! mip levels for smaller windows and changes in display scale.
use super::*;
use rune::{Path, Pixels};
use std::sync::{Arc, LazyLock};

fn embedded(bytes: &'static [u8]) -> Pixels {
    let cache = rune::image::ImageCache::new(Arc::new(|| {}));
    let image = cache.load(bytes);
    image.wait().expect("embedded About artwork");
    image.pixels().clone()
}

pub(super) fn backdrop(t: Theme, rail: f32, compact: bool) -> El {
    static DAY: LazyLock<Pixels> =
        LazyLock::new(|| embedded(include_bytes!("../../../assets/about-day.png")));
    static NIGHT: LazyLock<Pixels> =
        LazyLock::new(|| embedded(include_bytes!("../../../assets/about-night.png")));
    // The left and bottom edges fade to the active palette. Keep the horizon
    // below the satellite and above the links even in a wide, short window.
    el().pin(Some(rail), Some(0.), Some(0.), Some(0.))
        .fill(t.panel)
        .a11y_hidden()
        .child(
            el().key("about-sky")
                .pin(None, Some(0.), Some(0.), None)
                .w_full()
                .max_w(if compact { 480. } else { 600. })
                .aspect_ratio(2.5)
                .pixels(if t.light { &DAY } else { &NIGHT }),
        )
}

pub(super) fn app_icon(size: f32) -> El {
    static ICON: LazyLock<Pixels> =
        LazyLock::new(|| embedded(include_bytes!("../../../assets/GNSScope-256.png")));
    // Align the icon's rim with the text block. Only the outer 24 px on each
    // side are transparent. Keep the full gradient and rim in both themes.
    let inset = size * 24. / 208.;
    let side = size + 2. * inset;
    el().key("about-icon")
        .size(size, size)
        .min_w(size)
        .a11y_hidden()
        .child(el().absolute(-inset, -inset).size(side, side).pixels(&ICON))
}

pub(super) fn avatar(size: f32) -> El {
    // Local copy of @Sereinme's GitHub avatar. Opening About never fetches it.
    static AVATAR: LazyLock<Pixels> =
        LazyLock::new(|| embedded(include_bytes!("../../../assets/sereinme.png")));
    el().size(size, size).radius(size / 2.).pixels(&AVATAR)
}

pub(super) fn github(size: f32, ink: Color) -> El {
    // Primer Octicons, mark-github-24.svg. See licenses/octicons-MIT.txt.
    static MARK: LazyLock<Path> = LazyLock::new(|| {
        Path::from_svg(
            "M10.226 17.284c-2.965-.36-5.054-2.493-5.054-5.256 0-1.123.404-2.336 1.078-3.144-.292-.741-.247-2.314.09-2.965.898-.112 2.111.36 2.83 1.01.853-.269 1.752-.404 2.853-.404 1.1 0 1.999.135 2.807.382.696-.629 1.932-1.1 2.83-.988.315.606.36 2.179.067 2.942.72.854 1.101 2 1.101 3.167 0 2.763-2.089 4.852-5.098 5.234.763.494 1.28 1.572 1.28 2.807v2.336c0 .674.561 1.056 1.235.786 4.066-1.55 7.255-5.615 7.255-10.646C23.5 6.188 18.334 1 11.978 1 5.62 1 .5 6.188.5 12.545c0 4.986 3.167 9.12 7.435 10.669.606.225 1.19-.18 1.19-.786V20.63a2.9 2.9 0 0 1-1.078.224c-1.483 0-2.359-.808-2.987-2.313-.247-.607-.517-.966-1.034-1.033-.27-.023-.359-.135-.359-.27 0-.27.45-.471.898-.471.652 0 1.213.404 1.797 1.235.45.651.921.943 1.483.943.561 0 .92-.202 1.437-.719.382-.381.674-.718.944-.943",
        )
    });
    canvas(Shape::new().fill_path(&MARK, ink).view_box(24., 24.)).size(size, size)
}
