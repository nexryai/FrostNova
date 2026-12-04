#include <frostnova/media/probe.hpp>

#include <array>
#include <chrono>
#include <cstddef>
#include <cstdint>
#include <span>
#include <string>
#include <vector>

extern "C" {
#include <glib.h>
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/avutil.h>
#include <libavutil/channel_layout.h>
#include <libavutil/dict.h>
#include <libavutil/pixdesc.h>
}

namespace frostnova::media {
namespace {

// Give up when a crafted file makes probing wait for more input.
constexpr std::int64_t timeout_us = 5'000'000;
constexpr std::uint32_t max_streams = 128;
constexpr std::size_t layout_name_size = 128;

struct Stream {
    std::uint32_t index = 0;
    std::string codec_type;
    std::string codec_name;
    std::string codec_long_name;
    std::string profile;
    std::string bit_rate;
    std::uint32_t width = 0;
    std::uint32_t height = 0;
    std::string sample_rate;
    std::uint32_t channels = 0;
    std::string channel_layout;
    std::string pix_fmt;
};

struct Media {
    double duration = 0.0;
    bool has_duration = false;
    std::string format;
    std::vector<Stream> streams;
};

struct Deadline {
    std::chrono::steady_clock::time_point end;
};

struct Request {
    const char *path = nullptr;
    const char *formats = nullptr;
};

auto interrupt(void *data) noexcept -> int {
    const auto *deadline = static_cast<const Deadline *>(data);
    return std::chrono::steady_clock::now() >= deadline->end ? 1 : 0;
}

[[nodiscard]] auto text(const char *value) -> std::string {
    return value == nullptr ? std::string{} : std::string{value};
}

[[nodiscard]] auto positive_number(std::int64_t value) -> std::string {
    return value > 0 ? std::to_string(value) : std::string{};
}

[[nodiscard]] auto has_profile(int profile) noexcept -> bool {
#ifdef AV_PROFILE_UNKNOWN
    return profile != AV_PROFILE_UNKNOWN;
#else
    return profile != FF_PROFILE_UNKNOWN;
#endif
}

[[nodiscard]] auto layout_name(const AVChannelLayout &layout) -> std::string {
    if (layout.nb_channels <= 0) {
        return {};
    }
    std::array<char, layout_name_size> name{};
    if (av_channel_layout_describe(&layout, name.data(), name.size()) < 0) {
        return {};
    }
    return name.data();
}

[[nodiscard]] auto read_stream(const AVStream &stream) -> Stream {
    Stream result;
    if (stream.codecpar == nullptr) {
        return result;
    }
    const AVCodecParameters &parameters = *stream.codecpar;
    result.index = static_cast<std::uint32_t>(stream.index);
    result.codec_type = text(av_get_media_type_string(parameters.codec_type));
    result.codec_name = text(avcodec_get_name(parameters.codec_id));
    if (const AVCodecDescriptor *descriptor = avcodec_descriptor_get(parameters.codec_id); descriptor != nullptr) {
        result.codec_long_name = text(descriptor->long_name);
    }
    if (has_profile(parameters.profile)) {
        result.profile = text(avcodec_profile_name(parameters.codec_id, parameters.profile));
    }
    result.bit_rate = positive_number(parameters.bit_rate);
    if (parameters.width > 0) {
        result.width = static_cast<std::uint32_t>(parameters.width);
    }
    if (parameters.height > 0) {
        result.height = static_cast<std::uint32_t>(parameters.height);
    }
    if (parameters.sample_rate > 0) {
        result.sample_rate = std::to_string(parameters.sample_rate);
    }
    if (parameters.ch_layout.nb_channels > 0) {
        result.channels = static_cast<std::uint32_t>(parameters.ch_layout.nb_channels);
    }
    result.channel_layout = layout_name(parameters.ch_layout);
    if (parameters.codec_type == AVMEDIA_TYPE_VIDEO && parameters.format != AV_PIX_FMT_NONE) {
        result.pix_fmt = text(av_get_pix_fmt_name(static_cast<AVPixelFormat>(parameters.format)));
    }
    return result;
}

[[nodiscard]] auto read_media(AVFormatContext &context) -> Media {
    Media media;
    if (context.duration != AV_NOPTS_VALUE && context.duration >= 0) {
        media.duration = static_cast<double>(context.duration) / static_cast<double>(AV_TIME_BASE);
        media.has_duration = true;
    }
    if (context.iformat != nullptr) {
        media.format = text(context.iformat->long_name);
    }
    if (context.nb_streams != 0) {
        const std::span<AVStream *> streams(context.streams, context.nb_streams);
        for (std::size_t index = 0; index < streams.size() && index < max_streams; ++index) {
            const AVStream *stream = streams[index];
            if (stream != nullptr) {
                media.streams.push_back(read_stream(*stream));
            }
        }
    }
    return media;
}

auto open(const Request &request, Media &media) -> bool {
    AVFormatContext *context = avformat_alloc_context();
    if (context == nullptr) {
        return false;
    }
    Deadline deadline{std::chrono::steady_clock::now() + std::chrono::microseconds(timeout_us)};
    context->interrupt_callback = AVIOInterruptCB{interrupt, &deadline};
    context->max_streams = static_cast<int>(max_streams);
    AVDictionary *options = nullptr;
    av_dict_set(&options, "protocol_whitelist", "file", 0);
    av_dict_set(&options, "format_whitelist", request.formats, 0);
    const int opened = avformat_open_input(&context, request.path, nullptr, &options);
    av_dict_free(&options);
    if (opened < 0) {
        avformat_close_input(&context);
        return false;
    }
    if (avformat_find_stream_info(context, nullptr) < 0) {
        avformat_close_input(&context);
        return false;
    }
    media = read_media(*context);
    avformat_close_input(&context);
    return true;
}

auto duplicate(const std::string &value, char *&target) -> bool {
    target = nullptr;
    if (value.empty()) {
        return true;
    }
    // The pointer crosses the C ABI and is released by fn_media_free.
    target = g_strdup(value.c_str());
    return target != nullptr;
}

void free_string(char *&value) noexcept {
    g_free(value);
    value = nullptr;
}

void free_media(FnMedia &media) noexcept {
    if (media.stream_count != 0) {
        const std::span<FnMediaStream> streams(media.streams, media.stream_count);
        for (FnMediaStream &stream : streams) {
            free_string(stream.codec_type);
            free_string(stream.codec_name);
            free_string(stream.codec_long_name);
            free_string(stream.profile);
            free_string(stream.bit_rate);
            free_string(stream.sample_rate);
            free_string(stream.channel_layout);
            free_string(stream.pix_fmt);
        }
    }
    g_free(media.streams);
    media = FnMedia{};
}

auto publish_streams(const Media &media, FnMedia &output) -> bool {
    if (media.streams.empty()) {
        return true;
    }
    output.streams = g_new0(FnMediaStream, media.streams.size());
    if (output.streams == nullptr) {
        return false;
    }
    output.stream_count = static_cast<std::uint32_t>(media.streams.size());
    const std::span<FnMediaStream> streams(output.streams, media.streams.size());
    for (std::size_t index = 0; index < media.streams.size(); ++index) {
        const Stream &source = media.streams[index];
        FnMediaStream &target = streams[index];
        target.index = source.index;
        target.width = source.width;
        target.height = source.height;
        target.channels = source.channels;
        if (!duplicate(source.codec_type, target.codec_type) || !duplicate(source.codec_name, target.codec_name) || !duplicate(source.codec_long_name, target.codec_long_name) || !duplicate(source.profile, target.profile) || !duplicate(source.bit_rate, target.bit_rate) ||
            !duplicate(source.sample_rate, target.sample_rate) || !duplicate(source.channel_layout, target.channel_layout) || !duplicate(source.pix_fmt, target.pix_fmt)) {
            return false;
        }
    }
    return true;
}

auto publish(const Media &media, FnMedia &output) -> bool {
    FnMedia result{};
    result.duration = media.duration;
    result.has_duration = media.has_duration ? 1 : 0;
    if (!duplicate(media.format, result.format) || !publish_streams(media, result)) {
        free_media(result);
        return false;
    }
    output = result;
    return true;
}

} // namespace
} // namespace frostnova::media

using namespace frostnova::media;

extern "C" {

auto fn_media_probe(const char *path, const char *formats, FnMedia *media) noexcept -> int {
    if (path == nullptr || formats == nullptr || media == nullptr) {
        return 1;
    }
    *media = FnMedia{};
    Media result;
    if (!open(Request{.path = path, .formats = formats}, result) || !publish(result, *media)) {
        return 1;
    }
    return 0;
}

void fn_media_free(FnMedia *media) noexcept {
    if (media != nullptr) {
        free_media(*media);
    }
}
}
