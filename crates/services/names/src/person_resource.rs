//! Jellyfin's person as a response: the person's columns, with the base item, image tags and counts that the view shows.
use std::collections::BTreeMap;

use larafin_db::{Image, Person, Text};
use larafin_item_resources::{BaseItem, extends};
use larafin_scoped::Scope;

use crate::browse::{NameCounts, PersonView, name_user_data};

#[larafin_macros::serialize_extension(view = PersonView, model = Person, rename_all = "PascalCase", transform = larafin_item_resources::Kinds("Person"), clone)]
impl PersonResource {
    #[append(extends)]
    fn base(&self, view: &PersonView) -> BaseItem<'_> {
        let id = self.id.simple().to_string();
        let user_data = view.visible("UserData").then(|| name_user_data("Person", &self.name, &id, view.favorites.contains(&id)));
        let primary = self.primary();
        let image_tags = primary.map(|i| (Text::borrowed("Primary"), Image::cache_tag(i))).into_iter().collect();
        let image_blur_hashes = primary.and_then(|i| Some((Image::cache_tag(i), Text::borrowed(i.blurhash.as_deref()?))))
            .map(|(tag, hash)| BTreeMap::from([(Text::borrowed("Primary"), BTreeMap::from([(tag, hash)]))])).unwrap_or_default();
        BaseItem { location_type: Some("FileSystem"), user_data, image_tags: Some(image_tags), image_blur_hashes,
            ..BaseItem::new("Person", id, self.name.as_str(), view.server_id.clone(), "Unknown") }
    }

    #[append(flatten)]
    fn counts(&self, view: &PersonView) -> NameCounts {
        NameCounts::of(view.tally.as_ref(), &self.id.simple().to_string())
    }

    fn primary(&self) -> Option<&Image> {
        self.images.as_ref().and_then(|images| images.iter().find(|i| i.kind == "Primary"))
    }
}
