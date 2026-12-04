#pragma once

// The C ABI between the native video surface and `src/player.rs`.
//
// The GTK thread functions must run on the GTK thread. The mpv client API may
// block on that thread, so Rust owns each mpv handle and passes it only to the
// worker-thread functions. The structs match `#[repr(C)]` structs in Rust.

#include <cstdint>

struct _WebKitWebView;
using WebKitWebView = struct _WebKitWebView;
struct mpv_handle;

extern "C" {

// The video box as fractions of the window.
struct FnMargins {
    double left;
    double top;
    double right;
    double bottom;
};

struct FnVideoSize {
    std::int64_t width;
    std::int64_t height;
};

// What a handle reported since it opened.
struct FnEvents {
    int loaded;
    int error;
    FnVideoSize size;
};

// The window around the player: 0 is normal, 1 is theater mode (fullscreen
// with the page and the ambient light), and 2 is fullscreen video.
using FnDisplay = int;

// GTK thread.
void fn_player_attach(WebKitWebView *view) noexcept;
auto fn_player_open(WebKitWebView *view, const char *path, int video, int *error) noexcept -> mpv_handle *;
void fn_player_detach(WebKitWebView *view) noexcept;
void fn_player_viewport(WebKitWebView *view, FnMargins margins) noexcept;
void fn_player_video_size(WebKitWebView *view, FnVideoSize size) noexcept;
void fn_player_compact(WebKitWebView *view, int enable) noexcept;
void fn_player_display(WebKitWebView *view, FnDisplay display) noexcept;

// Any thread.
auto fn_player_fullscreen() noexcept -> bool;
void fn_player_dispatch(void (*run)(void *), void *data) noexcept;

// Worker threads; never the GTK thread.
void fn_player_drain(mpv_handle *mpv, FnEvents *events) noexcept;
}
