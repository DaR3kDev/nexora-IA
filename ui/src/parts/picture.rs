//! Still pictures that come from the logic, like the photo of a channel.

use std::sync::Arc;

use gpui::{ImageSource, Img, ObjectFit, RenderImage, StyledImage, img};

use crate::state::PreviewFrame;

/// Ready to be drawn as many times as needed.
#[derive(Debug, Clone)]
pub struct Picture(Arc<RenderImage>);

impl Picture {
    /// `None` if the pixels are not as many as the size says.
    pub fn new(frame: PreviewFrame) -> Option<Self> {
        let buffer = image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra)?;
        let frame = image::Frame::new(buffer);
        Some(Self(Arc::new(RenderImage::new(vec![frame]))))
    }

    /// Fills the size it is given.
    pub(crate) fn draw(&self) -> Img {
        img(ImageSource::Render(self.0.clone())).object_fit(ObjectFit::Cover)
    }
}
