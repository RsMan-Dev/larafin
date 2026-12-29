#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct Body {
    pub(crate) group_name: Option<String>,
    pub(crate) group_id: Option<String>,
    pub(crate) playlist_item_id: Option<String>,
    #[serde(default)]
    pub(crate) playlist_item_ids: Vec<String>,
    #[serde(default)]
    pub(crate) playing_queue: Vec<String>,
    #[serde(default)]
    pub(crate) item_ids: Vec<String>,
    #[serde(default)]
    pub(crate) playing_item_position: usize,
    #[serde(default)]
    pub(crate) start_position_ticks: i64,
    #[serde(default)]
    pub(crate) position_ticks: i64,
    #[serde(default)]
    pub(crate) new_index: usize,
    pub(crate) mode: Option<String>,
    #[serde(default)]
    pub(crate) ignore_wait: bool,
    #[serde(default)]
    pub(crate) clear_playlist: bool,
    #[serde(default)]
    pub(crate) clear_playing_item: bool,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct PingBody {
    pub(crate) ping: Option<i64>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct BufferBody {
    pub(crate) when: Option<String>,
    pub(crate) position_ticks: Option<i64>,
    pub(crate) is_playing: Option<bool>,
    pub(crate) playlist_item_id: Option<String>,
}
