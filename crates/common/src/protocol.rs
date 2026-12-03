//! Limits for the data that crosses the decoder process boundary.

/// The longest side of a decoded photo.
pub const MAX_IMAGE_SIDE: u32 = 4096;
/// The bounding box of decoded video frames.
pub const MAX_VIDEO_WIDTH: u32 = 960;
pub const MAX_VIDEO_HEIGHT: u32 = 540;
/// Decoded video runs at a constant frame rate so a frame index maps to a time.
pub const VIDEO_FPS: u32 = 24;
/// Decoded audio is interleaved signed 16-bit little-endian stereo PCM.
pub const AUDIO_RATE: u32 = 48_000;
pub const AUDIO_CHANNELS: u32 = 2;
/// The slowest and fastest playback rates.
pub const MIN_RATE: f64 = 0.5;
pub const MAX_RATE: f64 = 2.0;
/// The latest start position accepted by the decoder, in seconds.
pub const MAX_START: f64 = 1_000_000.0;

/// Returns the frame size that fits a source of the given size into the video box.
pub fn fit_video(width: u32, height: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (MAX_VIDEO_WIDTH, MAX_VIDEO_HEIGHT);
    }
    let scale = f64::min(
        1.0,
        f64::min(
            f64::from(MAX_VIDEO_WIDTH) / f64::from(width),
            f64::from(MAX_VIDEO_HEIGHT) / f64::from(height),
        ),
    );
    let even = |value: f64| ((value / 2.0).round() as u32 * 2).max(2);
    (
        even(f64::from(width) * scale).min(MAX_VIDEO_WIDTH),
        even(f64::from(height) * scale).min(MAX_VIDEO_HEIGHT),
    )
}

/// Checks a frame size received from the window process.
pub fn valid_video_size(width: u32, height: u32) -> bool {
    (2..=MAX_VIDEO_WIDTH).contains(&width)
        && (2..=MAX_VIDEO_HEIGHT).contains(&height)
        && width.is_multiple_of(2)
        && height.is_multiple_of(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_landscape_and_portrait_sources() {
        assert_eq!(fit_video(1920, 1080), (960, 540));
        assert_eq!(fit_video(1080, 1920), (304, 540));
        assert_eq!(fit_video(640, 480), (640, 480));
        assert_eq!(fit_video(0, 0), (960, 540));
        assert_eq!(fit_video(99_999, 1), (960, 2));
        for (width, height) in [(1920, 1080), (1080, 1920), (333, 777), (7, 3)] {
            let (width, height) = fit_video(width, height);
            assert!(valid_video_size(width, height));
        }
    }
}
