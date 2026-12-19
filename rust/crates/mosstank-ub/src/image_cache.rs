//! The images a canvas's owner asked the client for, by the id they were
//! asked by: each is asked for once, and given back when it is no longer
//! drawn or the session ends (the client holds one until then).

use std::collections::HashMap;

use crate::canvas::{MapImage, MapUi};

/// Images held, let go of in the order they were first had.
#[derive(Debug, Default)]
pub struct ImageCache {
    images: HashMap<u32, MapImage>,
    order: Vec<u32>,
}

impl ImageCache {
    /// The image held for `id`, else what `ask` gets; an answer of no image
    /// is not kept, so the next call asks again.
    pub fn get_or_ask(&mut self, id: u32, ask: impl FnOnce() -> MapImage) -> MapImage {
        if let Some(held) = self.images.get(&id) {
            return *held;
        }
        let image = ask();
        if image.is_valid() {
            self.images.insert(id, image);
            self.order.push(id);
        }
        image
    }

    /// Lets go of every image whose id is not to be kept.
    pub fn release_unless(&mut self, ui: &mut dyn MapUi, keep: impl Fn(u32) -> bool) {
        let images = &mut self.images;
        self.order.retain(|id| {
            if keep(*id) {
                return true;
            }
            if let Some(image) = images.remove(id) {
                ui.release_image(image);
            }
            false
        });
    }

    /// Lets go of every image.
    pub fn release_all(&mut self, ui: &mut dyn MapUi) {
        self.release_unless(ui, |_| false);
    }
}
