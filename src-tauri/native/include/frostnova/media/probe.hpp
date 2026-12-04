#pragma once

// Media metadata read with libavformat and libavcodec.
//
// The probe runs on a worker thread. The caller owns the result and releases
// it with fn_media_free. Every string is a UTF-8 copy that is null when the
// library does not know the value. The structs match the `#[repr(C)]` structs
// in `src-tauri/src/properties.rs`.

#include <cstdint>

extern "C" {

struct FnMediaStream {
    std::uint32_t index;
    char *codec_type;
    char *codec_name;
    char *codec_long_name;
    char *profile;
    char *bit_rate;
    std::uint32_t width;
    std::uint32_t height;
    char *sample_rate;
    std::uint32_t channels;
    char *channel_layout;
    char *pix_fmt;
};

struct FnMedia {
    double duration;
    int has_duration;
    char *format;
    std::uint32_t stream_count;
    FnMediaStream *streams;
};

// Returns 0 and fills `media`, or nonzero and leaves it empty.
auto fn_media_probe(const char *path, const char *formats, FnMedia *media) noexcept -> int;

void fn_media_free(FnMedia *media) noexcept;
}
