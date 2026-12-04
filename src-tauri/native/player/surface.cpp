// Native libmpv video surface under the webview.
//
// GTK owns the GL context: a GtkGLArea sits below the WebKitWebView in a
// GtkOverlay, and the webview draws the player controls with a transparent
// background. Decoded frames never cross the JavaScript bridge. The ambient
// light is rendered here for every video frame mpv delivers.
//
// libmpv's client API may block on the thread that renders, so the GTK thread
// only creates and frees the render context and draws. Rust owns the mpv
// handle and calls the client API from worker threads.
#include <frostnova/player/surface.hpp>

#include <algorithm>
#include <array>
#include <atomic>
#include <clocale>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <string>
#include <string_view>

#include <dlfcn.h>
#include <epoxy/egl.h>
#include <epoxy/gl.h>
#include <mpv/client.h>
#include <mpv/render_gl.h>
#include <webkit2/webkit2.h>

// The layouts must match the #[repr(C)] structs in `src/player.rs`.
static_assert(sizeof(FnMargins) == 4 * sizeof(double) && alignof(FnMargins) == alignof(double));
static_assert(sizeof(FnVideoSize) == 2 * sizeof(std::int64_t) && alignof(FnVideoSize) == alignof(std::int64_t));
static_assert(sizeof(FnEvents) == 2 * sizeof(int) + sizeof(FnVideoSize) && offsetof(FnEvents, size) == 2 * sizeof(int));

namespace frostnova::player {
namespace {

// The ambient light samples the frame at the size the original canvas used.
constexpr GLsizei ambient_width = 64;
constexpr GLsizei ambient_height = 36;
constexpr gint64 ambient_fade_us = 1'000'000;
constexpr int compact_width = 480;
constexpr int compact_height = 320;
constexpr GLint default_alignment = 4;
constexpr std::size_t shader_log_size = 512;
// The ambient light needs a video box at least this many pixels wide and high.
constexpr double minimum_box = 2.0;
constexpr GLsizei minimum_video = 4;
constexpr double half = 0.5;

struct Size {
    int width = 0;
    int height = 0;
};

enum class Observe : std::uint8_t { width = 1, height = 2 };

enum class Display : std::uint8_t { normal = 0, theater = 1, fullscreen = 2 };

struct Ambient {
    GLuint vao = 0;
    std::array<GLuint, 2> fbo{};
    std::array<GLuint, 2> texture{};
    GLuint blur = 0;
    GLuint show = 0;
    GLint blur_texel = -1;
    GLint show_fade = -1;
};

struct Player {
    GtkWidget *area = nullptr;
    GtkWindow *window = nullptr;
    mpv_render_context *render = nullptr;
    std::atomic<bool> dirty = false;
    bool compact = false;
    Display display = Display::normal;
    int old_width = 0;
    int old_height = 0;
    FnMargins margins{};
    FnVideoSize video{};
    gint64 ambient_start = 0;
    Ambient ambient;
};

constexpr std::string_view vertex_source = "out vec2 uv;\n"
                                           "void main() {\n"
                                           "    vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);\n"
                                           "    uv = p;\n"
                                           "    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);\n"
                                           "}\n";

// The original CSS: 120% size, blur(100px), brightness(0.6), saturate(2), opacity 0.7.
// The blur runs once on the small sample, so the window-sized pass reads one texel.
constexpr std::string_view blur_source = "uniform sampler2D frame;\n"
                                         "uniform vec2 texel;\n"
                                         "in vec2 uv;\n"
                                         "out vec4 color;\n"
                                         "void main() {\n"
                                         "    vec3 sum = vec3(0.0);\n"
                                         "    float total = 0.0;\n"
                                         "    for (int x = -4; x <= 4; x++) {\n"
                                         "        for (int y = -4; y <= 4; y++) {\n"
                                         "            float w = exp(-float(x * x + y * y) / 8.0);\n"
                                         "            sum += texture(frame, uv + vec2(x, y) * texel).rgb * w;\n"
                                         "            total += w;\n"
                                         "        }\n"
                                         "    }\n"
                                         "    color = vec4(sum / total, 1.0);\n"
                                         "}\n";

constexpr std::string_view show_source = "uniform sampler2D frame;\n"
                                         "uniform float fade;\n"
                                         "in vec2 uv;\n"
                                         "out vec4 color;\n"
                                         "void main() {\n"
                                         "    vec3 c = texture(frame, (uv - 0.5) / 1.2 + 0.5).rgb * 0.6;\n"
                                         "    float l = dot(c, vec3(0.2126, 0.7152, 0.0722));\n"
                                         "    c = clamp(mix(vec3(l), c, 2.0), 0.0, 1.0);\n"
                                         "    color = vec4(c * 0.7 * fade, 1.0);\n"
                                         "}\n";

constexpr std::array<const char *, 4> margin_options = {"video-margin-ratio-left", "video-margin-ratio-top", "video-margin-ratio-right", "video-margin-ratio-bottom"};

// The GTK and GLib cast macros are C-style casts; these name the conversions.
[[nodiscard]] auto gl_area(GtkWidget *widget) noexcept -> GtkGLArea * {
    return reinterpret_cast<GtkGLArea *>(widget);
}

[[nodiscard]] auto widget(auto *object) noexcept -> GtkWidget * {
    return reinterpret_cast<GtkWidget *>(object);
}

template <typename Handler> void connect(gpointer instance, const char *signal, Handler *handler, gpointer data, GConnectFlags flags = static_cast<GConnectFlags>(0)) noexcept {
    g_signal_connect_data(instance, signal, reinterpret_cast<GCallback>(handler), data, nullptr, flags);
}

void warn(const char *message) noexcept {
    const std::array<GLogField, 2> fields = {GLogField{"MESSAGE", message, -1}, GLogField{"PRIORITY", "4", -1}};
    g_log_structured_array(G_LOG_LEVEL_WARNING, fields.data(), fields.size());
}

[[nodiscard]] auto window_fullscreen() noexcept -> std::atomic<bool> & {
    static std::atomic<bool> fullscreen = false;
    return fullscreen;
}

auto gl_proc(void * /*context*/, const char *name) noexcept -> void * {
    if (eglGetCurrentContext() != EGL_NO_CONTEXT) {
        return reinterpret_cast<void *>(eglGetProcAddress(name));
    }
    // GTK on X11 uses GLX.
    using GetProc = void *(*)(const char *);
    static GetProc glx = [] {
        void *library = dlopen("libGL.so.1", RTLD_LAZY | RTLD_LOCAL);
        return library == nullptr ? nullptr : reinterpret_cast<GetProc>(dlsym(library, "glXGetProcAddressARB"));
    }();
    return glx == nullptr ? nullptr : glx(name);
}

auto update(gpointer data) noexcept -> gboolean {
    auto *player = static_cast<Player *>(data);
    player->dirty.store(false);
    if (player->render != nullptr) {
        gtk_gl_area_make_current(gl_area(player->area));
        if ((mpv_render_context_update(player->render) & MPV_RENDER_UPDATE_FRAME) != 0U) {
            gtk_gl_area_queue_render(gl_area(player->area));
        }
    }
    return G_SOURCE_REMOVE;
}

// Called from mpv's threads; GTK must only be used on the UI thread.
//
// Redraw only when mpv has a frame, and queue it at idle priority: wry
// delivers IPC replies to the webview from idle sources, and a frame source
// that always outranks them would freeze the interface while video plays on
// a slow GPU. Sources of equal priority are dispatched together.
void frame_ready(void *data) noexcept {
    auto *player = static_cast<Player *>(data);
    bool expected = false;
    if (player->dirty.compare_exchange_strong(expected, true)) {
        g_main_context_invoke_full(nullptr, G_PRIORITY_DEFAULT_IDLE, update, player, nullptr);
    }
}

[[nodiscard]] auto compile(GLenum type, std::string_view version, std::string_view body) noexcept -> GLuint {
    // glShaderSource takes the lengths too, so the sources need no terminator.
    // NOLINTNEXTLINE(bugprone-suspicious-stringview-data-usage)
    const std::array<const GLchar *, 2> sources = {version.data(), body.data()};
    const std::array<GLint, 2> lengths = {static_cast<GLint>(version.size()), static_cast<GLint>(body.size())};
    const GLuint shader = glCreateShader(type);
    glShaderSource(shader, static_cast<GLsizei>(sources.size()), sources.data(), lengths.data());
    glCompileShader(shader);
    GLint compiled = GL_FALSE;
    glGetShaderiv(shader, GL_COMPILE_STATUS, &compiled);
    if (compiled == GL_FALSE) {
        std::array<GLchar, shader_log_size> log{};
        glGetShaderInfoLog(shader, static_cast<GLsizei>(log.size()), nullptr, log.data());
        warn(log.data());
    }
    return shader;
}

[[nodiscard]] auto link(std::string_view version, std::string_view fragment_source) noexcept -> GLuint {
    const GLuint vertex = compile(GL_VERTEX_SHADER, version, vertex_source);
    const GLuint fragment = compile(GL_FRAGMENT_SHADER, version, fragment_source);
    const GLuint program = glCreateProgram();
    glAttachShader(program, vertex);
    glAttachShader(program, fragment);
    glLinkProgram(program);
    glDeleteShader(vertex);
    glDeleteShader(fragment);
    GLint linked = GL_FALSE;
    glGetProgramiv(program, GL_LINK_STATUS, &linked);
    if (linked == GL_FALSE) {
        glDeleteProgram(program);
        return 0;
    }
    glUseProgram(program);
    glUniform1i(glGetUniformLocation(program, "frame"), 0);
    glUseProgram(0);
    return program;
}

void ambient_free(Ambient &ambient) noexcept {
    if (ambient.blur != 0) {
        glDeleteProgram(ambient.blur);
    }
    if (ambient.show != 0) {
        glDeleteProgram(ambient.show);
    }
    if (ambient.vao != 0) {
        glDeleteVertexArrays(1, &ambient.vao);
        glDeleteFramebuffers(static_cast<GLsizei>(ambient.fbo.size()), ambient.fbo.data());
        glDeleteTextures(static_cast<GLsizei>(ambient.texture.size()), ambient.texture.data());
    }
    ambient = Ambient{};
}

[[nodiscard]] auto ambient_init(Player &player) noexcept -> bool {
    Ambient &ambient = player.ambient;
    if (ambient.show != 0) {
        return true;
    }
    GdkGLContext *context = gtk_gl_area_get_context(gl_area(player.area));
    const bool uses_es = context != nullptr && gdk_gl_context_get_use_es(context) != FALSE;
    const std::string_view version = uses_es ? "#version 300 es\nprecision mediump float;\n" : "#version 150\n";
    ambient.blur = link(version, blur_source);
    ambient.show = link(version, show_source);
    if (ambient.blur == 0 || ambient.show == 0) {
        ambient_free(ambient);
        return false;
    }
    ambient.blur_texel = glGetUniformLocation(ambient.blur, "texel");
    ambient.show_fade = glGetUniformLocation(ambient.show, "fade");
    glGenVertexArrays(1, &ambient.vao);
    glGenTextures(static_cast<GLsizei>(ambient.texture.size()), ambient.texture.data());
    glGenFramebuffers(static_cast<GLsizei>(ambient.fbo.size()), ambient.fbo.data());
    for (std::size_t i = 0; i < ambient.texture.size(); ++i) {
        glBindTexture(GL_TEXTURE_2D, ambient.texture.at(i));
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, ambient_width, ambient_height, 0, GL_RGBA, GL_UNSIGNED_BYTE, nullptr);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        glBindFramebuffer(GL_FRAMEBUFFER, ambient.fbo.at(i));
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, ambient.texture.at(i), 0);
    }
    glBindTexture(GL_TEXTURE_2D, 0);
    return true;
}

struct Rect {
    GLint x = 0;
    GLint y = 0;
    GLsizei width = 0;
    GLsizei height = 0;
};

// The displayed video inside the margins, in GL coordinates whose origin is
// the bottom left.
[[nodiscard]] auto video_rect(const Player &player, Size surface) noexcept -> Rect {
    const FnMargins &margins = player.margins;
    const double box_x = margins.left * surface.width;
    const double box_y = margins.bottom * surface.height;
    const double box_width = surface.width * (1.0 - margins.left - margins.right);
    const double box_height = surface.height * (1.0 - margins.top - margins.bottom);
    if (box_width < minimum_box || box_height < minimum_box) {
        return {};
    }
    const double scale = std::min(box_width / static_cast<double>(player.video.width), box_height / static_cast<double>(player.video.height));
    const auto video_width = static_cast<GLsizei>(std::lround(static_cast<double>(player.video.width) * scale));
    const auto video_height = static_cast<GLsizei>(std::lround(static_cast<double>(player.video.height) * scale));
    return {
        .x = static_cast<GLint>(std::lround(box_x + ((box_width - video_width) * half))),
        .y = static_cast<GLint>(std::lround(box_y + ((box_height - video_height) * half))),
        .width = video_width,
        .height = video_height,
    };
}

// Fills the area around the video with a blurred copy of the current frame.
void draw_ambient(Player &player, GLuint target, Size surface) noexcept {
    if (player.display == Display::fullscreen || player.video.width <= 0 || player.video.height <= 0) {
        return;
    }
    const Rect video = video_rect(player, surface);
    if (video.width < minimum_video || video.height < minimum_video || !ambient_init(player)) {
        return;
    }
    const Ambient &ambient = player.ambient;

    const gint64 now = g_get_monotonic_time();
    if (player.ambient_start == 0) {
        player.ambient_start = now;
    }
    const float fade = std::min(1.0F, static_cast<float>(now - player.ambient_start) / static_cast<float>(ambient_fade_us));

    glDisable(GL_SCISSOR_TEST);
    glDisable(GL_BLEND);
    glDisable(GL_DEPTH_TEST);
    glBindFramebuffer(GL_READ_FRAMEBUFFER, target);
    glBindFramebuffer(GL_DRAW_FRAMEBUFFER, ambient.fbo[0]);
    glBlitFramebuffer(video.x + 1, video.y + 1, video.x + video.width - 1, video.y + video.height - 1, 0, 0, ambient_width, ambient_height, GL_COLOR_BUFFER_BIT, GL_LINEAR);
    glBindVertexArray(ambient.vao);
    glActiveTexture(GL_TEXTURE0);

    glBindFramebuffer(GL_FRAMEBUFFER, ambient.fbo[1]);
    glViewport(0, 0, ambient_width, ambient_height);
    glUseProgram(ambient.blur);
    glUniform2f(ambient.blur_texel, 1.0F / ambient_width, 1.0F / ambient_height);
    glBindTexture(GL_TEXTURE_2D, ambient.texture[0]);
    glDrawArrays(GL_TRIANGLES, 0, 3);

    glBindFramebuffer(GL_FRAMEBUFFER, target);
    glViewport(0, 0, surface.width, surface.height);
    glUseProgram(ambient.show);
    glUniform1f(ambient.show_fade, fade);
    glBindTexture(GL_TEXTURE_2D, ambient.texture[1]);
    glEnable(GL_SCISSOR_TEST);
    const GLint right = video.x + video.width;
    const GLint top = video.y + video.height;
    const std::array<Rect, 4> bars = {
        Rect{.x = 0, .y = 0, .width = surface.width, .height = video.y},
        Rect{.x = 0, .y = top, .width = surface.width, .height = surface.height - top},
        Rect{.x = 0, .y = video.y, .width = video.x, .height = video.height},
        Rect{.x = right, .y = video.y, .width = surface.width - right, .height = video.height},
    };
    for (const Rect &bar : bars) {
        if (bar.width > 0 && bar.height > 0) {
            glScissor(bar.x, bar.y, bar.width, bar.height);
            glDrawArrays(GL_TRIANGLES, 0, 3);
        }
    }
    glDisable(GL_SCISSOR_TEST);
    glBindVertexArray(0);
    glBindTexture(GL_TEXTURE_2D, 0);
    glUseProgram(0);
}

// GTK uses this context to copy the area into the window and can leave pixel
// transfer state behind, which would make mpv upload frames from the wrong
// memory; mpv and the ambient pass leave their own state. Reset what either
// side assumes is at its default.
void reset_state(int width, int height) noexcept {
    glBindBuffer(GL_PIXEL_PACK_BUFFER, 0);
    glBindBuffer(GL_PIXEL_UNPACK_BUFFER, 0);
    constexpr std::array<GLenum, 8> stores = {GL_PACK_ROW_LENGTH, GL_PACK_SKIP_ROWS, GL_PACK_SKIP_PIXELS, GL_UNPACK_ROW_LENGTH, GL_UNPACK_SKIP_ROWS, GL_UNPACK_SKIP_PIXELS, GL_UNPACK_IMAGE_HEIGHT, GL_UNPACK_SKIP_IMAGES};
    for (const GLenum store : stores) {
        glPixelStorei(store, 0);
    }
    glPixelStorei(GL_PACK_ALIGNMENT, default_alignment);
    glPixelStorei(GL_UNPACK_ALIGNMENT, default_alignment);
    glActiveTexture(GL_TEXTURE0);
    glBindTexture(GL_TEXTURE_2D, 0);
    glBindVertexArray(0);
    glUseProgram(0);
    constexpr std::array<GLenum, 5> capabilities = {GL_SCISSOR_TEST, GL_BLEND, GL_DEPTH_TEST, GL_STENCIL_TEST, GL_CULL_FACE};
    for (const GLenum capability : capabilities) {
        glDisable(capability);
    }
    glColorMask(GL_TRUE, GL_TRUE, GL_TRUE, GL_TRUE);
    glViewport(0, 0, width, height);
}

auto draw(GtkGLArea *area, GdkGLContext * /*context*/, gpointer data) noexcept -> gboolean {
    auto *player = static_cast<Player *>(data);
    if (player->render == nullptr) {
        glClearColor(0.0F, 0.0F, 0.0F, 1.0F);
        glClear(GL_COLOR_BUFFER_BIT);
        return TRUE;
    }
    const int scale = gtk_widget_get_scale_factor(widget(area));
    const int width = gtk_widget_get_allocated_width(widget(area)) * scale;
    const int height = gtk_widget_get_allocated_height(widget(area)) * scale;
    GLint bound = 0;
    glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &bound);
    const auto target = static_cast<GLuint>(bound);
    mpv_opengl_fbo fbo{.fbo = bound, .w = width, .h = height, .internal_format = 0};
    int flip = 1;
    std::array<mpv_render_param, 3> params = {
        mpv_render_param{MPV_RENDER_PARAM_OPENGL_FBO, &fbo},
        mpv_render_param{MPV_RENDER_PARAM_FLIP_Y, &flip},
        mpv_render_param{MPV_RENDER_PARAM_INVALID, nullptr},
    };
    reset_state(width, height);
    mpv_render_context_render(player->render, params.data());
    draw_ambient(*player, target, Size{.width = width, .height = height});
    glBindFramebuffer(GL_FRAMEBUFFER, target);
    reset_state(width, height);
    return TRUE;
}

void set_display(Player &player, Display display) noexcept;

void set_compact(Player &player, bool enable) noexcept {
    if (enable == player.compact) {
        return;
    }
    if (enable) {
        set_display(player, Display::normal);
        gtk_window_get_size(player.window, &player.old_width, &player.old_height);
        gtk_window_resize(player.window, compact_width, compact_height);
    } else {
        gtk_window_resize(player.window, player.old_width, player.old_height);
    }
    gtk_window_set_keep_above(player.window, enable ? TRUE : FALSE);
    player.compact = enable;
}

// Theater mode and fullscreen video both fill the screen; fullscreen video
// also drops the ambient light, and the interface hides the page around it.
void set_display(Player &player, Display display) noexcept {
    if (display == player.display) {
        return;
    }
    if (display != Display::normal) {
        set_compact(player, false);
        gtk_window_fullscreen(player.window);
    } else {
        gtk_window_unfullscreen(player.window);
    }
    player.display = display;
    if (player.render != nullptr) {
        gtk_gl_area_queue_render(gl_area(player.area));
    }
}

// Frees the render context while the GL context is still usable. The mpv
// core keeps running until its owner destroys it.
void release(Player &player) noexcept {
    if (player.render != nullptr) {
        gtk_gl_area_make_current(gl_area(player.area));
        mpv_render_context_set_update_callback(player.render, nullptr, nullptr);
        mpv_render_context_free(player.render);
        player.render = nullptr;
    }
    player.video = FnVideoSize{};
    player.ambient_start = 0;
}

// Ends playback: closing the player also leaves fullscreen.
void stop(Player &player) noexcept {
    release(player);
    set_compact(player, false);
    set_display(player, Display::normal);
    gtk_widget_hide(player.area);
}

void unrealize(GtkWidget *area, gpointer data) noexcept {
    auto *player = static_cast<Player *>(data);
    release(*player);
    gtk_gl_area_make_current(gl_area(area));
    ambient_free(player->ambient);
}

void destroy(GtkWidget * /*overlay*/, gpointer data) noexcept {
    auto *player = static_cast<Player *>(data);
    release(*player);
    // A frame update may still be queued, so the Player stays allocated; the
    // window closes only when the app exits.
    g_object_unref(player->area);
}

auto window_state(GtkWidget * /*window*/, GdkEventWindowState *event, gpointer data) noexcept -> gboolean {
    auto *player = static_cast<Player *>(data);
    const bool fullscreen = (event->new_window_state & GDK_WINDOW_STATE_FULLSCREEN) != 0;
    window_fullscreen().store(fullscreen);
    // The compositor can leave fullscreen on its own; follow it, or the next
    // request for the same mode would look like it had nothing to do.
    if (!fullscreen && player->display != Display::normal) {
        player->display = Display::normal;
        if (player->render != nullptr) {
            gtk_gl_area_queue_render(gl_area(player->area));
        }
    }
    return FALSE;
}

[[nodiscard]] auto player_of(WebKitWebView *view) noexcept -> Player * {
    return static_cast<Player *>(g_object_get_data(reinterpret_cast<GObject *>(view), "fn-player"));
}

[[nodiscard]] auto set_margin_options(mpv_handle *mpv, const FnMargins &margins) noexcept -> int {
    const std::array<double, 4> values = {margins.left, margins.top, margins.right, margins.bottom};
    int result = 0;
    for (std::size_t i = 0; i < values.size() && result >= 0; ++i) {
        std::array<char, G_ASCII_DTOSTR_BUF_SIZE> text{};
        result = mpv_set_option_string(mpv, margin_options.at(i), g_ascii_dtostr(text.data(), static_cast<gint>(text.size()), values.at(i)));
    }
    return result;
}

[[nodiscard]] auto create_render_context(Player &player, mpv_handle *mpv) noexcept -> int {
    gtk_widget_show(player.area);
    // A file opened at startup can arrive before GTK realizes the area.
    gtk_widget_realize(player.area);
    gtk_gl_area_make_current(gl_area(player.area));
    GdkGLContext *context = gtk_gl_area_get_context(gl_area(player.area));
    if (gtk_gl_area_get_error(gl_area(player.area)) != nullptr || context == nullptr || gdk_gl_context_get_current() != context) {
        return MPV_ERROR_VO_INIT_FAILED;
    }
    mpv_opengl_init_params init{.get_proc_address = gl_proc, .get_proc_address_ctx = nullptr};
    std::string api = MPV_RENDER_API_TYPE_OPENGL;
    std::array<mpv_render_param, 3> params = {
        mpv_render_param{MPV_RENDER_PARAM_API_TYPE, api.data()},
        mpv_render_param{MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, &init},
        mpv_render_param{MPV_RENDER_PARAM_INVALID, nullptr},
    };
    const int result = mpv_render_context_create(&player.render, mpv, params.data());
    if (result >= 0) {
        mpv_render_context_set_update_callback(player.render, frame_ready, &player);
    }
    return result;
}

[[nodiscard]] auto configure(mpv_handle *mpv, bool video, const FnMargins &margins) noexcept -> int {
    // Read only the given local file: no configuration, scripts, network
    // helpers, external subtitle or audio files, or playlist references.
    const std::array<std::array<const char *, 2>, 17> options = {{
        {"config", "no"},
        {"load-scripts", "no"},
        {"ytdl", "no"},
        {"load-unsafe-playlists", "no"},
        {"access-references", "no"},
        {"sub-auto", "no"},
        {"audio-file-auto", "no"},
        {"cover-art-auto", "no"},
        {"sid", "no"},
        {"osd-level", "0"},
        {"input-default-bindings", "no"},
        {"input-vo-keyboard", "no"},
        {"keep-open", "yes"},
        {"audio-fallback-to-null", "yes"},
        {"hwdec", "auto-safe"},
        {"vo", "libmpv"},
        {"vid", video ? "auto" : "no"},
    }};
    for (const auto &[name, value] : options) {
        const int result = mpv_set_option_string(mpv, name, value);
        if (result < 0) {
            return result;
        }
    }
    // Built-in Lua scripts (stats, console, track selection, ...) are not
    // needed. Older mpv versions lack some of these options, so ignore errors.
    for (const char *script : {"load-stats-overlay", "load-osd-console", "load-auto-profiles", "load-select", "load-positioning", "load-commands", "load-context-menu"}) {
        static_cast<void>(mpv_set_option_string(mpv, script, "no"));
    }
    return set_margin_options(mpv, margins);
}

[[nodiscard]] auto open(Player &player, const char *path, bool video, int &error) noexcept -> mpv_handle * {
    stop(player);
    // mpv refuses to start unless numbers use the C locale; GTK sets the user's.
    static_cast<void>(std::setlocale(LC_NUMERIC, "C"));
    mpv_handle *mpv = mpv_create();
    if (mpv == nullptr) {
        error = MPV_ERROR_NOMEM;
        return nullptr;
    }
    int result = configure(mpv, video, player.margins);
    if (result >= 0) {
        result = mpv_initialize(mpv);
    }
    if (result >= 0) {
        result = mpv_observe_property(mpv, static_cast<std::uint64_t>(Observe::width), "dwidth", MPV_FORMAT_INT64);
    }
    if (result >= 0) {
        result = mpv_observe_property(mpv, static_cast<std::uint64_t>(Observe::height), "dheight", MPV_FORMAT_INT64);
    }
    if (result >= 0 && video) {
        result = create_render_context(player, mpv);
    }
    if (result >= 0) {
        std::array<const char *, 3> args = {"loadfile", path, nullptr};
        result = mpv_command_async(mpv, 0, args.data());
    }
    if (result < 0) {
        stop(player);
        mpv_terminate_destroy(mpv);
        error = result;
        return nullptr;
    }
    return mpv;
}

void attach(WebKitWebView *view) noexcept {
    GtkWidget *web = widget(view);
    GtkWidget *parent = gtk_widget_get_parent(web);
    GtkWidget *overlay = gtk_overlay_new();
    auto *player = std::make_unique<Player>().release();
    player->window = reinterpret_cast<GtkWindow *>(gtk_widget_get_toplevel(web));
    player->area = gtk_gl_area_new();
    g_object_ref(player->area);
    gtk_gl_area_set_auto_render(gl_area(player->area), FALSE);
    gtk_widget_set_no_show_all(player->area, TRUE);
    gtk_widget_set_can_focus(player->area, FALSE);
    gtk_container_add(reinterpret_cast<GtkContainer *>(overlay), player->area);

    g_object_ref(web);
    gtk_container_remove(reinterpret_cast<GtkContainer *>(parent), web);
    if (g_type_check_instance_is_a(reinterpret_cast<GTypeInstance *>(parent), gtk_box_get_type()) != FALSE) {
        gtk_box_pack_start(reinterpret_cast<GtkBox *>(parent), overlay, TRUE, TRUE, 0);
    } else {
        gtk_container_add(reinterpret_cast<GtkContainer *>(parent), overlay);
    }
    gtk_overlay_add_overlay(reinterpret_cast<GtkOverlay *>(overlay), web);
    g_object_unref(web);

    const GdkRGBA transparent{};
    webkit_web_view_set_background_color(view, &transparent);
    gtk_widget_show(overlay);
    gtk_widget_show(web);
    // Removing the webview from its parent dropped its keyboard focus. The
    // window may not be mapped yet, so focus it again when it is.
    gtk_widget_grab_focus(web);
    g_signal_connect_object(overlay, "map", reinterpret_cast<GCallback>(gtk_widget_grab_focus), web, G_CONNECT_SWAPPED);
    connect(player->area, "render", draw, player);
    connect(player->area, "unrealize", unrealize, player);
    connect(player->window, "window-state-event", window_state, player);
    connect(overlay, "destroy", destroy, player);
    g_object_set_data(reinterpret_cast<GObject *>(view), "fn-player", player);
}

struct Call {
    void (*run)(void *) = nullptr;
    void *data = nullptr;
};

auto call(gpointer data) noexcept -> gboolean {
    const std::unique_ptr<Call> job{static_cast<Call *>(data)};
    job->run(job->data);
    return G_SOURCE_REMOVE;
}

void drain(mpv_handle *mpv, FnEvents &events) noexcept {
    for (;;) {
        const mpv_event *event = mpv_wait_event(mpv, 0);
        switch (event->event_id) {
            case MPV_EVENT_NONE:
                return;
            case MPV_EVENT_FILE_LOADED:
                events.loaded = 1;
                break;
            case MPV_EVENT_COMMAND_REPLY:
                if (event->error < 0) {
                    events.error = event->error;
                }
                break;
            case MPV_EVENT_END_FILE: {
                const auto *end = static_cast<const mpv_event_end_file *>(event->data);
                if (end->reason == MPV_END_FILE_REASON_ERROR) {
                    events.error = end->error;
                }
                break;
            }
            case MPV_EVENT_PROPERTY_CHANGE: {
                const auto *property = static_cast<const mpv_event_property *>(event->data);
                const std::int64_t value = property->format == MPV_FORMAT_INT64 ? *static_cast<const std::int64_t *>(property->data) : 0;
                if (event->reply_userdata == static_cast<std::uint64_t>(Observe::width)) {
                    events.size.width = value;
                } else if (event->reply_userdata == static_cast<std::uint64_t>(Observe::height)) {
                    events.size.height = value;
                }
                break;
            }
            default:
                break;
        }
    }
}

} // namespace
} // namespace frostnova::player

using namespace frostnova::player;

extern "C" {

void fn_player_attach(WebKitWebView *view) noexcept {
    attach(view);
}

// Starts a player for one local file and returns its mpv handle, which the
// caller owns, or null with an mpv error code.
auto fn_player_open(WebKitWebView *view, const char *path, int video, int *error) noexcept -> mpv_handle * {
    Player *player = player_of(view);
    if (player == nullptr) {
        *error = MPV_ERROR_UNINITIALIZED;
        return nullptr;
    }
    return open(*player, path, video != 0, *error);
}

// Stops rendering, and leaves fullscreen, before the owner destroys the handle.
void fn_player_detach(WebKitWebView *view) noexcept {
    stop(*player_of(view));
}

// Places the video inside the box the interface reserves for it; the owner
// sets the matching mpv properties from a worker thread.
void fn_player_viewport(WebKitWebView *view, FnMargins margins) noexcept {
    Player &player = *player_of(view);
    player.margins = margins;
    if (player.render != nullptr) {
        gtk_gl_area_queue_render(gl_area(player.area));
    }
}

// Records the displayed video size for the ambient light.
void fn_player_video_size(WebKitWebView *view, FnVideoSize size) noexcept {
    Player &player = *player_of(view);
    player.video = size;
    if (player.render != nullptr) {
        gtk_gl_area_queue_render(gl_area(player.area));
    }
}

void fn_player_compact(WebKitWebView *view, int enable) noexcept {
    set_compact(*player_of(view), enable != 0);
}

void fn_player_display(WebKitWebView *view, FnDisplay display) noexcept {
    if (display >= static_cast<FnDisplay>(Display::normal) && display <= static_cast<FnDisplay>(Display::fullscreen)) {
        set_display(*player_of(view), static_cast<Display>(display));
    }
}

// Whether the window is fullscreen, including when the compositor changed it.
auto fn_player_fullscreen() noexcept -> bool {
    return window_fullscreen().load();
}

// Runs a job on the GTK thread ahead of redraws. While video plays, frame
// redraws are always pending and would starve idle-priority work.
void fn_player_dispatch(void (*run)(void *), void *data) noexcept {
    auto job = std::make_unique<Call>(Call{.run = run, .data = data});
    g_main_context_invoke_full(nullptr, G_PRIORITY_HIGH, call, job.release(), nullptr);
}

void fn_player_drain(mpv_handle *mpv, FnEvents *events) noexcept {
    drain(mpv, *events);
}
}
