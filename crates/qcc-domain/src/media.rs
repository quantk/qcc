//! Files too large to hand over whole that the app plays or draws: video, sound and 3D
//! models. `thread.read_file_range` gives parts of these and of no others, since
//! `thread.read_file` gives no bytes of a binary file.

/// The media type of a video, sound or model file, by its name; `None` for any other.
pub fn media_mime(name: &str) -> Option<&'static str> {
    let (_, extension) = name.rsplit_once('.')?;
    Some(match extension.to_ascii_lowercase().as_str() {
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "ogv" => "video/ogg",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "m4a" => "audio/mp4",
        "flac" => "audio/flac",
        "stl" => "model/stl",
        "glb" => "model/gltf-binary",
        _ => return None,
    })
}

/// Whether a type of [`media_mime`] is one a player plays.
pub fn is_played_mime(mime: &str) -> bool {
    mime.starts_with("video/") || mime.starts_with("audio/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_extension_names_media() {
        assert_eq!(media_mime("/a/demo.MP4"), Some("video/mp4"));
        assert_eq!(media_mime("part.v2.stl"), Some("model/stl"));
        for other in ["notes.txt", "mp4", "a.mp4.txt", "model.gltf", "model.blend", ".env"] {
            assert_eq!(media_mime(other), None, "{other}");
        }
    }
}
