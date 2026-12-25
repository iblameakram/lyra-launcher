use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Image, Picture};

/// Render any inline SVG at an exact pixel size so icons never depend on broken system themes
/// and never force oversized natural dimensions inside GTK4 containers.
pub fn picture_from_svg(svg: &'static str, size: i32) -> Picture {
    let bytes = glib::Bytes::from_static(svg.as_bytes());
    let stream = gtk4::gio::MemoryInputStream::from_bytes(&bytes);
    let pic = Picture::new();
    pic.set_size_request(size, size);
    pic.set_can_shrink(true);
    pic.set_hexpand(false);
    pic.set_vexpand(false);
    if let Ok(pb) = gtk4::gdk_pixbuf::Pixbuf::from_stream_at_scale(
        &stream,
        size,
        size,
        true,
        gtk4::gio::Cancellable::NONE,
    ) {
        pic.set_paintable(Some(&gdk::Texture::for_pixbuf(&pb)));
    }
    pic
}

fn svg_icon(body: &str, color: &str, size: i32) -> Image {
    let xml = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\" \
         fill=\"none\" stroke=\"{color}\" stroke-width=\"1.9\" stroke-linecap=\"round\" stroke-linejoin=\"round\">\
         {body}</svg>"
    );
    let bytes = glib::Bytes::from_owned(xml.into_bytes());
    let stream = gtk4::gio::MemoryInputStream::from_bytes(&bytes);
    let img = Image::new();
    img.set_pixel_size(size);
    if let Ok(pb) = gtk4::gdk_pixbuf::Pixbuf::from_stream_at_scale(
        &stream,
        size * 2,
        size * 2,
        true,
        gtk4::gio::Cancellable::NONE,
    ) {
        img.set_paintable(Some(&gdk::Texture::for_pixbuf(&pb)));
    }
    img
}

pub fn icon(name: &str, color: &str, size: i32) -> Image {
    let body = match name {
        "home" => "<path d=\"M3 10.5 12 3l9 7.5\"/><path d=\"M5 9.5V20a1 1 0 0 0 1 1h4v-6h4v6h4a1 1 0 0 0 1-1V9.5\"/>",
        "friends" => "<path d=\"M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2\"/><circle cx=\"9\" cy=\"7\" r=\"4\"/><path d=\"M22 21v-2a4 4 0 0 0-3-3.87\"/><path d=\"M16 3.13a4 4 0 0 1 0 7.75\"/>",
        "fixes" => "<rect x=\"2\" y=\"3\" width=\"20\" height=\"14\" rx=\"2\"/><path d=\"M8 21h8\"/><path d=\"M12 17v4\"/>",
        "settings" => "<circle cx=\"12\" cy=\"12\" r=\"3\"/><path d=\"M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.01a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.01a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z\"/>",
        "diagnostics" => "<path d=\"M22 12h-4l-3 9L9 3l-3 9H2\"/>",
        "play" => "<polygon points=\"6 4 20 12 6 20 6 4\" fill=\"currentColor\"/>",
        "stop" => "<rect x=\"5\" y=\"5\" width=\"14\" height=\"14\" rx=\"2\" fill=\"currentColor\"/>",
        "tune" => "<path d=\"M4 21v-7\"/><path d=\"M4 10V3\"/><path d=\"M12 21v-9\"/><path d=\"M12 8V3\"/><path d=\"M20 21v-5\"/><path d=\"M20 12V3\"/><path d=\"M1 14h6\"/><path d=\"M9 8h6\"/><path d=\"M17 16h6\"/>",
        "trash" => "<path d=\"M3 6h18\"/><path d=\"M8 6V4h8v2\"/><path d=\"M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6\"/>",
        "refresh" => "<path d=\"M21 12a9 9 0 1 1-2.64-6.36L21 8\"/><path d=\"M21 3v5h-5\"/>",
        "copy" => "<rect x=\"9\" y=\"9\" width=\"13\" height=\"13\" rx=\"2\"/><path d=\"M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1\"/>",
        "save" => "<path d=\"M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z\"/><polyline points=\"17 21 17 13 7 13 7 21\"/><polyline points=\"7 3 7 8 15 8\"/>",
        "folder" => "<path d=\"M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z\"/>",
        "search" => "<circle cx=\"11\" cy=\"11\" r=\"8\"/><path d=\"m21 21-4.3-4.3\"/>",
        _ => "<circle cx=\"12\" cy=\"12\" r=\"6\"/>",
    };
    let rendered = if name == "play" || name == "stop" {
        body.replace("currentColor", color)
    } else {
        body.to_string()
    };
    svg_icon(&rendered, color, size)
}
