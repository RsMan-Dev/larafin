use crate::effects::Effects;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImageQuery {
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
    pub fill_width: Option<u32>,
    pub fill_height: Option<u32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    #[default = 90]
    pub quality: u32,
    /// The image's `image_tag`: the URL changes with the image, so the answer can be cached for good.
    pub tag: Option<String>,
    /// `png`, `webp` or `jpg`; another value keeps the default (PNG when transparent, else JPEG).
    pub format: Option<String>,
    /// The share of the item played, in percent: a bar along the bottom edge.
    pub percent_played: Option<f64>,
    /// Unplayed episodes: a count badge in the top right corner.
    pub unplayed_count: Option<u32>,
    /// A radius of blur, in pixels.
    pub blur: Option<u32>,
    /// A `#rrggbb` or `#aarrggbb` colour behind the picture.
    pub background_color: Option<String>,
    /// The opacity of the shade over the picture, 0.4 when not a number; absent, no shade.
    pub foreground_layer: Option<String>,
    /// The image's position of its type, when the path has none.
    pub image_index: Option<usize>,
}

pub(crate) fn quality(query: &ImageQuery) -> u8 {
    query.quality.clamp(1, 100) as u8
}

/// The box a picture must fit in, each side optional.
pub(crate) type Bounds = (Option<u32>, Option<u32>);

/// What a request asks of the picture: the box to fit in, the smallest width and height asked for, and the effects.
/// `None` when it asks for neither a size nor an effect.
pub(crate) fn asked(query: &ImageQuery) -> Option<(Bounds, Effects)> {
    let min = |sizes: [Option<u32>; 3]| sizes.into_iter().flatten().min();
    let bounds = (min([query.max_width, query.width, query.fill_width]), min([query.max_height, query.height, query.fill_height]));
    let fx = Effects::of(query);
    (bounds != (None, None) || fx != Effects::default()).then_some((bounds, fx))
}
